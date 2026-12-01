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

import re

from .dice import (
    Die, Roller, normalise_face, proficiency_from_dice, validate_character_dice,
)
from .gate import EXCESS_CAP, Gate, modifier_for
from . import environment
from . import rules
from .state import (
    Campaign, StateStore, Entity, RollRecord, EventRecord, new_id, now,
)


# --------------------------------------------------------------------------- #
# Errors — each is a *rejected* action, surfaced to the GM so they can narrate it
# --------------------------------------------------------------------------- #
def _rating(ent, name: str):
    """A percentile rating on an actor: skill, characteristic, Luck, or Sanity."""
    key = str(name or "").strip().lower()
    if not key:
        return None
    tables = [
        ent.data.get("skills") or {},
        ent.data.get("characteristics") or {},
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
                return int(value)
    return None


class EngineError(Exception):
    """Base class for a rejected / illegal action."""


class EntityNotFoundError(EngineError):
    pass


class InsufficientPossessionError(EngineError):
    """Raised when transferring an item the source does not have."""

    def __init__(self, source: str, item: str) -> None:
        super().__init__(f"{source!r} does not have {item!r}")
        self.source = source
        self.item = item


class TargetDownError(EngineError):
    pass


class NotHereError(EngineError):
    """The item is not lying in the actor's current location."""

    def __init__(self, item: str) -> None:
        super().__init__(f"{item!r} is not here to take")
        self.item = item


class ItemNotFoundError(EngineError):
    """The actor does not hold the card in their hand."""

    def __init__(self, actor: str, item: str) -> None:
        super().__init__(f"{actor!r} does not have {item!r} in hand")
        self.actor = actor
        self.item = item


class AbilityNotFoundError(EngineError):
    """The held card has no such ability."""

    def __init__(self, actor: str, item: str, ability) -> None:
        super().__init__(f"{item!r} (held by {actor!r}) has no ability {ability!r}")
        self.actor = actor
        self.item = item
        self.ability = ability


class UnaffordableError(EngineError):
    """The actor's rolled pool cannot cover the ability's dice cost."""

    def __init__(self, actor: str, item: str, ability, missing: list) -> None:
        super().__init__(f"{actor!r} cannot afford {ability!r} on {item!r}: "
                         f"missing {', '.join(missing)}")
        self.actor = actor
        self.item = item
        self.ability = ability
        self.missing = missing


class ActorDownError(EngineError):
    """A downed entity cannot act."""

    def __init__(self, actor: str) -> None:
        super().__init__(f"{actor!r} is down and cannot act")
        self.actor = actor


class PendingAttackError(EngineError):
    """An enemy attack is unresolved; react or take it before acting again."""

    def __init__(self, actor: str) -> None:
        super().__init__(f"{actor!r} has an incoming attack to resolve first")
        self.actor = actor


class NoPendingAttackError(EngineError):
    """There is no incoming attack to react to or resolve."""

    def __init__(self, actor: str) -> None:
        super().__init__(f"{actor!r} has no incoming attack")
        self.actor = actor


class ReactionError(EngineError):
    """An unknown, already-used, or malformed defence reaction."""


class NotInHandError(EngineError):
    """In combat, the card is in the pack — not in a hand the actor can reach."""

    def __init__(self, actor: str, item: str) -> None:
        super().__init__(f"{actor!r} is in combat; {item!r} is in the pack, not in hand")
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
        self.store = store
        self.roller = roller or Roller()
        self.persist = persist and store is not None
        self._results: list[dict] = []  # most recent action results, for the GM
        # One-off migration: older saves kept a single flat scene on the character.
        # It belongs to wherever they are standing at load time.
        loc = campaign.current_location or ""
        if loc:
            for ent in campaign.entities.values():
                old = ent.data.get("scene")
                if isinstance(old, dict) and not isinstance(ent.data.get("scenes"), dict):
                    ent.data["scenes"] = {loc: ent.data.pop("scene")}
            # Standing in a place is enough to see what is openly beside you. This is
            # idempotent (it never heals), so a reload or restart cannot farm the
            # starting room; the lit-room heal belongs to an actual entry (D-018).
            for ent in campaign.entities.values():
                if ent.kind == "pc":
                    self._reveal_adjacent(ent, loc)

    # -- helpers --
    def _save(self) -> None:
        if self.persist and self.store is not None:
            self.store.save(self.campaign)

    def _resolve(self, ref: str) -> Entity:
        ent = self.campaign.entity(ref)
        if ent is None:
            raise EntityNotFoundError(f"No such entity: {ref!r}")
        return ent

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
        ent = self._resolve(actor)
        mod = (ent.data.get("modifiers") or {}).get(ability, 0)
        if not mod:
            mod = int((ent.data.get("proficiency") or {}).get(ability, 0) or 0)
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
    def attack(self, attacker: str, target: str, damage_formula: str | None = None,
               purpose: str | None = None):
        """Resolve one attack: to-hit vs AC, then (on a hit) apply damage.

        Uses the attacker's ``damage`` field by default. Returns an
        :class:`rules.AttackOutcome`. A natural 1 always misses; a natural 20
        always hits and doubles damage.
        """
        atk = self._resolve(attacker)
        if not atk.alive():
            raise ActorDownError(attacker)
        if atk.data.get("pending_attack"):
            raise PendingAttackError(attacker)
        tgt = self._resolve(target)
        if not tgt.alive():
            raise TargetDownError(f"{tgt.name!r} is already down")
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
        # A player's attack on a living enemy opens a *reaction window* rather than
        # letting the enemy hit instantly: its d20 is rolled now (and shown), the
        # player may spend leftover dice on defence, then resolves it. See
        # begin_pending_attack / react / resolve_pending.
        if atk.kind == "pc" and tgt.kind == "enemy":
            self.begin_pending_attack(atk, tgt.id)
        self._results.append(
            {"kind": "attack", "attacker": attacker, "target": target, "result": outcome.to_dict()}
        )
        # A combat strike is a round: the place charges its Sanity once, and a card
        # readied this round is still not active until the next one (D-018/D-019).
        self._advance_round(atk)
        return outcome

    # -- the enemy's answer: a pending attack + a dice-powered reaction window --
    def begin_pending_attack(self, actor_ent: Entity, target_ref: str) -> "dict | None":
        """Stage one attack from a living enemy against the actor.

        The d20 is rolled *now* so the table can see it; damage is not rolled until
        :meth:`resolve_pending`. The pending attack lives on the target entity's data,
        so it is part of the persisted source of truth and survives a refresh.
        """
        if actor_ent.data.get("pending_attack"):
            return None
        foe = self.campaign.entity(target_ref)
        if foe is None or foe.kind != "enemy" or not foe.alive():
            return None
        if not actor_ent.alive():
            return None
        to_hit = int(foe.data.get("to_hit", 0) or 0)
        rec = self.roll("1d20", actor=foe.id,
                        purpose=f"{foe.name} attacks {actor_ent.name}")
        natural = sum(rec.dice)
        ac = int(actor_ent.data.get("ac", 10) or 10)
        pending = {
            "id": new_id("atk"),
            "attacker": foe.id,
            "attacker_name": foe.name,
            "target": actor_ent.id,
            "d20": natural,
            "to_hit": to_hit,
            "total": natural + to_hit,
            "ac": ac,
            "defence": 0,
            "effective_ac": ac,
            "would_hit": attack_hits(natural, to_hit, ac),
            "used": [],
            "damage": foe.data.get("damage"),
            "reactions": [dict(r) for r in (actor_ent.data.get("reactions") or [])],
        }
        rec.outcome = "pending"
        actor_ent.data["pending_attack"] = pending
        self.record_event("attack_pending", {"actor": actor_ent.id, **pending})
        self._save()
        return pending

    def react(self, actor: str, reaction_id: str) -> dict:
        """Spend one reaction's dice cost to raise AC against the pending attack.

        Each reaction may be used once per attack; the pool is the real limit.
        """
        ent = self._resolve(actor)
        pending = ent.data.get("pending_attack")
        if not pending:
            raise NoPendingAttackError(actor)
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
        for attr, n in cost.items():
            pool[attr] = pool.get(attr, 0) - n
            if pool[attr] <= 0:
                del pool[attr]
        ent.data["pool"] = pool
        used.append(reaction_id)
        pending["used"] = used
        pending["defence"] = int(pending.get("defence", 0)) + int(reaction.get("defence", 0) or 0)
        pending["effective_ac"] = int(pending.get("ac", 10)) + pending["defence"]
        pending["would_hit"] = attack_hits(pending["d20"], pending["to_hit"],
                                           pending["effective_ac"],
                                           crit=self._hit_bounds()[0], fumble=self._hit_bounds()[1])
        ent.data["pending_attack"] = pending
        self.record_event("reaction", {"actor": ent.id, "reaction": reaction_id,
                                       "cost": cost, "defence": pending["defence"],
                                       "effective_ac": pending["effective_ac"]})
        self._save()
        return pending

    def resolve_pending(self, actor: str) -> dict:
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
        hit = attack_hits(natural, to_hit, ac, crit=crit, fumble=fumble)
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
                self.apply_damage(ent.id, damage,
                                  source=f"{pending['attacker_name']}'s attack")
        result = {**pending, "hit": hit, "damage": damage,
                  "damage_dice": damage_dice, "resolved": True}
        ent.data.pop("pending_attack", None)
        self.record_event("enemy_attack", {"actor": ent.id, **result})
        self._results.append({"kind": "enemy_attack", **result})
        self._save()
        return result

    # -- HP --
    def apply_damage(self, target: str, amount: int, source: str | None = None) -> int:
        """Reduce HP by ``amount`` (floored at 0). Records a damage event. Returns new HP."""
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
        self.record_event("damage", {"target": tgt.id, "amount": amount,
                                     "from": old, "to": new, "source": source})
        self._results.append({"kind": "damage", "target": target, "amount": amount,
                              "new_hp": new, "source": source})
        self._save()
        return new

    def heal(self, target: str, amount: int, source: str | None = None) -> int:
        if amount <= 0:
            return self._resolve(target).hp or 0
        tgt = self._resolve(target)
        cap = tgt.data.get("max_hp", tgt.hp or amount)
        new = min(cap, (tgt.hp or 0) + amount)
        tgt.data["hp"] = new
        self.record_event("heal", {"target": tgt.id, "amount": amount, "to": new, "source": source})
        self._results.append({"kind": "heal", "target": target, "amount": amount, "new_hp": new})
        self._save()
        return new

    # -- dicebound economy (decision D-013) --------------------------------
    def roll_round(self, actor: str = "pc", purpose: str | None = None) -> dict:
        """Dicebound: roll the actor's dice into a fresh attribute-point pool.

        Each die lands on one face; the face's attribute-points are summed into the
        actor's **pool** for the round, stored on the entity so it is part of the
        source of truth. The pool is *re-rolled each round* — but the die *faces* are
        not (they are a stable character property). The raw die value is consumed
        through the seeded roller (so the round is reproducible) but recorded as one
        ``roll_round`` event rather than as raw ``dN`` rolls, which read more naturally
        in the GM's context.
        """
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        dice = ent.data.get("dice") or []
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
        self.record_event("roll_round", {"actor": ent.id, "shown": shown, "pool": dict(pool)})
        self._results.append({"kind": "roll_round", "actor": actor, "shown": shown, "pool": dict(pool)})
        # A new pool is a new round: the place charges its Sanity once here (D-018),
        # and a card readied last round becomes active.
        self._advance_round(ent)
        self._save()
        return dict(pool)

    # -- hands: what the actor can reach in a fight (decision D-019) ------------
    def _hands(self, ent: Entity) -> list:
        """The item ids currently in the actor's hands (at most :data:`HAND_SLOTS`)."""
        hands = ent.data.get("hands")
        if not isinstance(hands, list):
            return []
        return [str(h) for h in hands if h]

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

    def equip(self, actor: str, item: str, replace: str | None = None) -> dict:
        """Ready an item into one of the two hands. It becomes active next round.

        Equipping — or swapping one hand item out for another — costs a round: the
        card is held at once, but :meth:`use_ability` refuses it until the round token
        has advanced. ``replace`` names the hand item to stow when both hands are full.
        """
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        card = self._find_item(ent, item)
        if card is None:
            raise ItemNotFoundError(actor, item)
        item_id = str(card.get("id") if isinstance(card, dict) else card)
        hands = self._hands(ent)
        if item_id in hands:
            raise EngineError(f"{item!r} is already in hand")
        ready = dict(ent.data.get("hand_ready") or {})
        replaced = None
        slots = int(self._rules().get("hand_slots", HAND_SLOTS))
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

    def unequip(self, actor: str, item: str) -> dict:
        """Stow a hand item back into the pack. Free — but the next equip costs a round."""
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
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

    def use_ability(self, actor: str, item: str, ability: str, target: str | None = None,
                    purpose: str | None = None, spend: dict | None = None):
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
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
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
            gate = self._build_gate(ent, target, check, cost, excess=bonus)
            rec = self.roll("1d20", actor=actor, purpose=purpose or f"{item_label}: {ability} gate")
            natural = sum(rec.dice)
            res = gate.resolve(natural)
            result = res.outcome  # "crit" | "success" | "partial" | "fail"
            effect = self._effect_for(ab, result)
            if result == "crit" and "damage" in effect:
                effect["damage"] = int(effect["damage"]) + force
            breakdown = gate.breakdown(natural)
            breakdown["force"] = force
            rec.outcome = result
        else:
            result = "done"
            effect = dict(ab.get("effect") or {})
            breakdown = None
        applied = self._apply_effect(ent, target, effect)
        # If the player just struck a living enemy, stage its answer. The d20 is
        # visible immediately; the player can spend leftover dice on a reaction
        # before resolve_pending rolls damage.
        pending = None
        if target and any("damage" in (ab.get(k) or {}) for k in
                          ("effect", "partial_effect", "fail_effect")):
            pending = self.begin_pending_attack(ent, target)
        payload = {"actor": ent.id, "item": item_label, "ability": ability, "cost": commit,
                   "result": result, "effect": effect, "target": target}
        if breakdown is not None:
            payload["gate"] = breakdown
        if pending:
            payload["pending_attack"] = pending
        self.record_event("ability_used", payload)
        out = {"kind": kind, "actor": actor, "item": item_label, "ability": ability,
               "cost": commit, "result": result, "target": target,
               **({"gate": breakdown} if breakdown else {}), **applied}
        if pending:
            out["pending_attack"] = pending
        self._results.append(out)
        self._save()
        return out

    def strike(self, actor: str, target: str, attribute: str | None = None,
               purpose: str | None = None) -> dict:
        """A bare-fisted attack: 1 Brawn or 1 Finesse, no bonus, no critical.

        The fallback when no weapon is in hand. It costs one attribute-point from the
        round's pool (the player names Brawn or Finesse; omitted, the engine takes the
        first the pool can pay). The d20 carries no to-hit bonus, a hit deals a flat
        1 damage, and a natural 20 is only a hit — never a doubled critical. Like any
        attack on a living enemy it stages the enemy's answer (D-015).
        """
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        tgt = self._resolve(target)
        if not tgt.alive():
            raise TargetDownError(f"{tgt.name!r} is already down")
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
        pool[attr] = int(pool[attr]) - cost
        if pool[attr] <= 0:
            del pool[attr]
        ent.data["pool"] = pool
        to_hit = int(tuned.get("fist_to_hit", 0) or 0)
        rec = self.roll("1d20" + (f"+{to_hit}" if to_hit else ""), actor=actor,
                        purpose=purpose or f"bare fist at {tgt.name}")
        natural = sum(rec.dice)
        crit_on, fumble_on, mult = self._hit_bounds()
        hit = attack_hits(natural, to_hit, tgt.ac or 0, crit=crit_on, fumble=fumble_on)
        rec.outcome = "hit" if hit else "miss"
        damage = 0
        critical = False
        if hit:
            damage = int(tuned.get("fist_damage", 1))
            if tuned.get("fist_crit") and natural == crit_on:
                critical = True
                damage *= mult
            self.apply_damage(tgt.id, damage, source=f"{ent.name}'s fist")
        # A living enemy answers; a killing blow provokes nothing (D-015).
        if tgt.alive():
            self.begin_pending_attack(ent, tgt.id)
        self._advance_round(ent)
        payload = {"actor": ent.id, "target": tgt.id, "attribute": attr,
                   "cost": {attr: cost}, "d20": natural, "ac": tgt.ac or 0, "hit": hit,
                   "critical": critical, "damage": damage}
        self.record_event("strike", payload)
        out = {"kind": "strike", **payload}
        self._results.append(out)
        self._save()
        return out

    def improvise(self, actor: str, item: str, ability: str | None = None,
                  target: str | None = None, purpose: str | None = None,
                  spend: dict | None = None) -> dict:
        """Grab an object in the room and use it this round — a quick action (D-019).

        A bottle, a glass, a chair: improvised things are *not* pack items. They are
        snatched and used in the same round, with no equip delay — the contrast with a
        readied card. They are spent by the act: an improvised object has ``uses``
        (default 1) and, when the last use is gone, it breaks and leaves the room.
        """
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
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
    def _build_gate(self, actor_ent, target_ref, check, cost, excess: int = 0) -> "Gate":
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
                target_tbl = tgt.data.get("resist", {}) or {}
        # Proficiency: the actor's d20 bonus for this attribute.
        prof_tbl = actor_ent.data.get("proficiency", {}) or {}
        prof = int(prof_tbl.get(ability, 0)) if ability else 0
        spent = int(cost.get(ability, 0)) if ability else 0
        return Gate(base=base, ability=ability, tag=tag, environment=env,
                    target=target_tbl, choice=choice, per_point=per_point,
                    proficiency=prof, partial=partial, spent=spent, excess=int(excess))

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

    def _apply_effect(self, actor_ent, target, effect: dict) -> dict:
        """Apply an ability's effect dict. Recognises damage / heal / sanity / grant /
        journal / condition; unknown keys pass through. Returns a small summary dict."""
        out: dict = {}
        for key, val in (effect or {}).items():
            if key == "damage":
                if target:
                    old = (self._resolve(target).hp or 0)
                    new = self.apply_damage(target, int(val), source=f"{actor_ent.name}'s {key}")
                    out["damage"] = old - new      # the amount actually dealt
                    out["new_hp"] = new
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
                    fact = next((f for f in self.campaign.facts if f.id == fid), None)
                    if fact is None:
                        continue
                    if actor_ent.id not in fact.known_by:
                        fact.known_by.append(actor_ent.id)
                    learned.append(fid)
                if learned:
                    out["learned"] = learned
                    self.record_event("fact_learned", {"entity": actor_ent.id,
                                                       "facts": learned})
            elif key == "condition":
                self.add_condition(actor_ent.name, val)
                out["condition"] = val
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
        """'here', 'left', 'escaped', or None when he is somewhere else.

        'here' is derived from where he stands, not stored, so a read cannot change
        the campaign. The two departures are recorded in the location's scene.
        """
        state = self._scene(self._resolve(actor)).get("captain")
        if state:
            return state
        return "here" if self._captain_at_current() else None

    def _here_objects(self) -> list:
        here = self.campaign.current_location
        return [e for e in self.campaign.entities.values()
                if e.kind == "object" and e.data.get("at") == here]

    def objects_here(self) -> list:
        """World objects lying in the current location, revealed or not."""
        return self._here_objects()

    def _here_features(self) -> list:
        here = self.campaign.entities.get(self.campaign.current_location)
        if here is None:
            return []
        return [f for f in (here.data.get("features") or []) if isinstance(f, dict)]

    # -- Environment (decision D-018): light status, lightsource, Sanity --------
    def _environment_status(self) -> str:
        """The light status of the place the party stands in (``''`` if unset)."""
        here = self.campaign.entities.get(self.campaign.current_location)
        if here is None:
            return ""
        return str(here.data.get("environment") or "").strip().lower()

    def _actor_light_tier(self, ent: Entity) -> int:
        """The strongest lightsource the actor is carrying (a candle=1, lantern=2)."""
        best = 0
        for ref in ent.data.get("inventory") or []:
            it_id = ref if isinstance(ref, str) else (ref.get("id") if isinstance(ref, dict) else None)
            if not it_id:
                continue
            world = self.campaign.entities.get(it_id)
            if world is not None:
                best = max(best, environment.light_tier_of_item(world.data))
        return best

    def _environment_vision_mod(self, actor_ent: Entity) -> int:
        """The place's Vision DC shift after the actor's light is folded in."""
        tuned = self._rules()
        return environment.vision_modifier(
            self._environment_status(), self._actor_light_tier(actor_ent),
            severity=tuned.get("env_severity"), vision=tuned.get("env_vision"),
        )

    def _apply_sanity(self, ent: Entity, delta: int, reason: str) -> int:
        """Change an actor's Sanity (floored at 0, capped at max) and record it."""
        old = int(ent.data.get("sanity", 0) or 0)
        new = max(0, old + delta)
        cap = int(ent.data.get("max_sanity", 0) or 0)
        if cap:
            new = min(cap, new)
        if new == old:
            return old
        ent.data["sanity"] = new
        self.record_event("sanity", {"entity": ent.id, "from": old, "to": new, "reason": reason})
        self._results.append({"kind": "sanity", "actor": ent.id, "from": old, "to": new,
                              "reason": reason})
        return new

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
        tuned = self._rules()
        delta = environment.sanity_per_round(
            status, tier, severity=tuned.get("env_severity"), sanity=tuned.get("env_sanity"),
        )
        ent.data["env_round"] = token  # mark paid even when the delta is 0
        if delta == 0:
            return
        self._apply_sanity(ent, delta, f"{status} (light {tier})" if status else "environment")

    def _advance_round(self, ent: Entity) -> None:
        """A new round begins (a roll of the dice, or a combat strike); pay the place."""
        ent.data["round_token"] = int(ent.data.get("round_token", 0) or 0) + 1
        self._tick_environment(ent)

    def _reveal_adjacent(self, ent: Entity, loc_id: str) -> dict:
        """What is directly beside the actor becomes visible — free, no dice.

        Stepping into a place reveals its *open* features, the objects lying out in
        it, and the NPCs standing in it. A feature marked ``hidden`` is not obvious
        at a glance: it takes a ``look`` (the optional "look harder" action) to find.
        Tucked items stay hidden until examined. This is the "you can see what is
        next to you" baseline that no longer needs a gated ``look``.
        """
        scene = self._scene(ent, create=True)
        loc = self.campaign.entities.get(loc_id)
        if loc is None:
            return {"features": [], "objects": [], "npcs": []}
        seen = [str(i) for i in (scene.get("features") or [])]
        for f in (loc.data.get("features") or []):
            fid = str(f.get("id"))
            if fid and not f.get("hidden") and fid not in seen:
                seen.append(fid)
        scene["features"] = seen
        revealed = [str(i) for i in (scene.get("revealed") or [])]
        found_objects: list[str] = []
        for e in self.campaign.entities.values():
            if e.kind != "object" or e.data.get("at") != loc_id or e.data.get("tucked"):
                continue
            feature = e.data.get("feature")
            if feature and str(feature) not in seen:
                continue  # sitting on something the actor cannot yet make out
            if e.id not in revealed:
                revealed.append(e.id)
                found_objects.append(e.id)
        scene["revealed"] = revealed
        unseen = [f for f in (loc.data.get("features") or [])
                  if str(f.get("id")) not in seen]
        scene["sight"] = "all" if not unseen else ("partial" if seen else "none")
        npcs = [e.name for e in self.campaign.entities.values()
                if e.kind == "npc" and e.data.get("location") == loc_id]
        scene["npcs"] = npcs
        return {"features": seen, "objects": found_objects, "npcs": npcs}

    def _lit_entry_heal(self, ent: Entity, loc_id: str) -> int:
        """A lit room heals a flat amount of Sanity the moment the actor steps in."""
        loc = self.campaign.entities.get(loc_id)
        if loc is None:
            return 0
        heal = environment.lit_entry_heal(
            loc.data.get("environment") or "",
            amount=self._rules().get("lit_entry_heal"),
        )
        if heal <= 0:
            return 0
        self._apply_sanity(ent, heal, "lit room")
        return heal

    def look(self, actor: str = "pc") -> dict:
        """Spend one Vision to look harder: find what the place is hiding.

        Standing somewhere already shows what is openly beside you (D-018). This
        optional action searches past that: a failure finds nothing new (but does
        not blind you to what you already see), a partial finds the nearest hidden
        thing, and a success finds all of it. It does not empty tucked items into
        the player's hands — that still takes an ``examine``.
        """
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
        scene = self._scene(ent, create=True)
        if self.captain_state(actor) == "escaped":
            raise EngineError("the boat has already left the dock")
        here = self.campaign.entities.get(self.campaign.current_location)
        where = here.name if here is not None else "here"
        pool = dict(ent.data.get("pool") or {})
        if int(pool.get("Vision", 0) or 0) < 1:
            raise UnaffordableError(actor, where, "look", ["Vision"])
        pool["Vision"] = int(pool["Vision"]) - 1
        if pool["Vision"] <= 0:
            del pool["Vision"]
        ent.data["pool"] = pool
        check = {"ability": "Vision", "dc": 12, "tag": "perception", "partial": 3}
        gate = self._build_gate(ent, None, check, {"Vision": 1})
        rec = self.roll("1d20", actor=actor, purpose=f"look around {where}")
        natural = sum(rec.dice)
        res = gate.resolve(natural)
        rec.outcome = res.outcome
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
        if res.outcome == "fail":
            note = ("Failure. The fog stays shut. It hides what you cannot already "
                    "see, but what is plainly here is still here.")
        elif not found_places:
            note = "You look harder, but see nothing you had not already made out."
        elif res.outcome == "partial":
            named = found_places[0].get("name") or "something"
            note = f"Partial. You can just make out: {named}. The rest stays hidden."
        else:
            names = [f.get("name") for f in self._here_features() if f.get("id") in seen]
            note = ("Success. You can see: " + ", ".join(names)
                    + ". Only what is out in the open is within reach.")
        self.record_fact("character", note, [ent.id])
        breakdown = gate.breakdown(natural)
        payload = {"actor": ent.id, "result": res.outcome, "note": note,
                   "found": [e.id for e in found], "revealed": list(revealed),
                   "places": list(seen), "gate": breakdown}
        self.record_event("look", payload)
        out = {"kind": "look", **payload}
        self._results.append(out)
        self._save()
        return out

    def examine(self, actor: str = "pc", feature: str = "") -> dict:
        """Look at one place the player can already see.

        This does not spend Vision and does not reveal the rest of the dock.
        A tucked item comes out only for the place being searched.
        """
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
        scene = self._scene(ent, create=True)
        key = str(feature or "").strip().lower()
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
        if match.get("id") not in examined:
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
        if found:
            named = ", ".join(e.name for e in found)
            note = f"You look closer at {match.get('name')} and find {named}."
        else:
            note = f"Nothing else is at {match.get('name')}."
        self.record_fact("character", note, [ent.id])
        payload = {"actor": ent.id, "feature": match.get("id"), "note": note,
                   "found": [e.id for e in found], "revealed": list(revealed)}
        self.record_event("examine", payload)
        out = {"kind": "examine", **payload}
        self._results.append(out)
        self._save()
        return out

    def talk(self, actor: str = "pc", topic: str = "ask") -> dict:
        """Speak with the captain before anything in the fog becomes a fight.

        ``ask`` costs nothing and reveals no objects. ``plea`` is a Resolve
        check: success leaves on his boat, failure means he casts off without
        you and the threat in the fog becomes apparent. ``stay`` is the choice
        to remain; he leaves, and the threat wakes. There is no fight while he
        is still at the tiller.
        """
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
        scene = self._scene(ent, create=True)
        if not self._captain_at_current():
            raise EngineError("the captain is not here")
        status = self.captain_state(actor)
        if status == "escaped":
            raise EngineError("the captain has already taken you off the dock")
        if status == "left":
            raise EngineError("the captain has already cast off")
        captain = self.campaign.entity("the-captain")
        lines = (captain.data.get("lines") if captain is not None else None) or {}
        topic = str(topic or "").strip().lower()
        gate = None
        if topic == "ask":
            text = lines.get("ask") or (
                "He will not meet your eye. The fog is not weather, he says. "
                "He brought you in. He will not stay to see what it hides.")
        elif topic == "stay":
            text = lines.get("stay") or (
                "You tell him to go. He does not argue. The boat pulls away, "
                "and the dock is quiet until it is not.")
            scene["captain"] = "left"
            scene["threat"] = True
        elif topic == "plea":
            dc = int(lines.get("plea_dc", 12) or 12)
            check = {"ability": "Resolve", "dc": dc, "tag": "persuade"}
            built = self._build_gate(ent, None, check, {})
            rec = self.roll("1d20", actor=actor, purpose="ask the captain to take you back")
            natural = sum(rec.dice)
            res = built.resolve(natural)
            rec.outcome = res.outcome
            gate = built.breakdown(natural)
            if res.outcome in ("success", "crit"):
                text = lines.get("plea_success") or (
                    "He nods once and casts off. The dock shrinks into the mist. "
                    "You do not see what was waiting in it.")
                scene["captain"] = "escaped"
            else:
                text = lines.get("plea_fail") or (
                    "He shakes his head and pushes off without you. The fog closes "
                    "over the gap, and something in it moves.")
                scene["captain"] = "left"
                scene["threat"] = True
        else:
            raise EngineError(f"no such conversation: {topic!r}")
        self.record_fact("character", text, [ent.id])
        payload = {"actor": ent.id, "topic": topic, "text": text,
                   "who": captain.name if captain is not None else "the captain",
                   "captain": scene.get("captain"), "threat": bool(scene.get("threat"))}
        if gate is not None:
            payload["gate"] = gate
        self.record_event("talk", payload)
        out = {"kind": "talk", **payload}
        self._results.append(out)
        self._save()
        return out

    def depart(self, actor: str = "pc") -> dict:
        """The captain agrees, in his own words, to take the player off the dock."""
        ent = self._resolve(actor)
        scene = self._scene(ent, create=True)
        if self.captain_state(actor) != "here":
            raise EngineError("the captain is no longer at the tiller")
        scene["captain"] = "escaped"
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
        scene["captain"] = "left"
        scene["threat"] = True
        self.record_event("remain", {"actor": ent.id})
        out = {"kind": "remain", "actor": ent.id, "captain": "left", "threat": True}
        self._results.append(out)
        self._save()
        return out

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
        if world is None or world.data.get("at") != here:
            self._results.append({"kind": "take", "actor": actor, "item": item,
                                  "rejected": True, "reason": "not here"})
            raise NotHereError(item)
        if world.data.get("improvised"):
            self._results.append({"kind": "take", "actor": actor, "item": item,
                                  "rejected": True, "reason": "improvised, not loot"})
            raise EngineError(f"{world.name!r} is not something you can pocket; use it now")
        noticed = {str(i) for i in (self._scene(ent).get("revealed") or [])}
        if world.data.get("tucked") and world.id not in noticed:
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
        ent.data.setdefault("inventory", []).append(card)
        world.data["at"] = None
        world.data["held_by"] = ent.id
        self.record_event("take", {"actor": ent.id, "item": world.id})
        self._results.append({"kind": "take", "actor": actor, "item": world.id,
                              "name": world.name, "rejected": False})
        self._save()
        return card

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

    def set_dice(self, actor: str, dice: list) -> dict:
        """Forge the actor's dice. Invalid builds change nothing.

        The stored proficiency table is recomputed from the new faces. The
        round pool is cleared because it was rolled from the previous faces.
        """
        issues = validate_character_dice(dice)
        if issues:
            raise EngineError("; ".join(issues))
        ent = self._resolve(actor)
        built = []
        for spec in dice:
            die = Die(id=str(spec.get("id") or "die"), faces=spec.get("faces") or [])
            built.append(die.to_dict())
        ent.data["dice"] = built
        tuned = self._rules()
        ent.data["proficiency"] = proficiency_from_dice(
            built, cap=tuned.get("prof_cap"), divisor=tuned.get("prof_divisor"))
        ent.data["dice_chosen"] = True
        ent.data["pool"] = {}
        self.record_event("dice_forged", {"actor": ent.id, "dice": built,
                                          "proficiency": ent.data["proficiency"]})
        self._results.append({"kind": "dice_forged", "actor": actor})
        self._save()
        return {"dice": built, "proficiency": dict(ent.data["proficiency"])}

    def accept_dice(self, actor: str) -> dict:
        """Keep the scenario's example dice and mark character creation done."""
        ent = self._resolve(actor)
        if not ent.data.get("dice"):
            raise EngineError(f"{actor!r} has no dice to keep")
        tuned = self._rules()
        ent.data["proficiency"] = proficiency_from_dice(
            ent.data["dice"], cap=tuned.get("prof_cap"), divisor=tuned.get("prof_divisor"))
        ent.data["dice_chosen"] = True
        self.record_event("dice_kept", {"actor": ent.id})
        self._results.append({"kind": "dice_kept", "actor": actor})
        self._save()
        return {"proficiency": dict(ent.data["proficiency"])}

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
        self.campaign.current_location = dest.id
        self.record_event("move", {"from": current, "to": dest.id})
        # Standing in a place reveals what is openly beside you — free, no dice
        # (D-018). A lit room also heals its flat Sanity on entry, once per entry.
        if pc is not None:
            seen = self._reveal_adjacent(pc, dest.id)
            healed = self._lit_entry_heal(pc, dest.id)
            if healed:
                self.record_event("lit_heal", {"actor": pc.id, "location": dest.id,
                                               "amount": healed})
            self.record_event("arrive", {"actor": pc.id, "location": dest.id, **seen})
        return dest.id

    def set_objective(self, name: str, status: str, **meta) -> None:
        self.campaign.objectives[name] = {"status": status, **meta}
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
        c = self.campaign
        chars = [e for e in c.entities.values() if e.kind in ("pc", "npc", "enemy")]
        return {
            "campaign_id": c.id,
            "scenario_id": c.scenario_id,
            "ruleset": c.ruleset,
            "status": c.status,
            "current_location": c.current_location,
            "objectives": c.objectives,
            "characters": [
                {
                    "id": e.id,
                    "name": e.name,
                    "kind": e.kind,
                    "hp": e.hp,
                    "max_hp": e.max_hp,
                    "ac": e.ac,
                    "conditions": e.conditions,
                    "inventory": [
                        i.get("name", i) if isinstance(i, dict) else i for i in e.inventory
                    ],
                }
                for e in chars
            ],
            "recent_rolls": [r.to_dict() for r in c.roll_log[-10:]],
            "recent_events": [ev.to_dict() for ev in c.event_log[-10:]],
        }
