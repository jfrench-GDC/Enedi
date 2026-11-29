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

from .dice import (
    Die, Roller, normalise_face, proficiency_from_dice, validate_character_dice,
)
from .gate import EXCESS_CAP, Gate, modifier_for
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


def attack_hits(natural: int, to_hit: int, ac: int) -> bool:
    """The d20-vs-AC rule, shared by immediate attacks and pending ones.

    A natural 1 always misses, a natural 20 always hits (and crits), otherwise
    ``d20 + to_hit >= ac``. Kept as a pure function so the reaction window and
    the normal attack path cannot disagree about what a hit is.
    """
    if natural == rules.FUMBLE_NATURAL:
        return False
    if natural == rules.CRIT_NATURAL:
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
        level = grade(roll, value)
        outcome = PercentileOutcome(
            roll=roll, value=value, difficulty=difficulty or "regular",
            level=level, tens=tens, units=units,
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
        pre = rules.resolve_attack(natural, to_hit, tgt.ac or 0, 0, dmg_formula)
        rec.outcome = "hit" if pre.hit else "miss"
        dmg_total = 0
        if pre.hit and dmg_formula:
            dmg_roll = self.roll(dmg_formula, actor=attacker,
                                purpose=f"damage for {attacker}->{tgt.name}")
            dmg_total = dmg_roll.total
        outcome = rules.resolve_attack(natural, to_hit, tgt.ac or 0, dmg_total, dmg_formula)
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
                                           pending["effective_ac"])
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
        hit = attack_hits(natural, to_hit, ac)
        damage = 0
        damage_dice: list = []
        if hit:
            formula = pending.get("damage")
            if formula:
                rec = self.roll(formula, actor=pending["attacker"],
                                purpose=f"damage: {pending['attacker_name']} -> {ent.name}")
                damage = int(rec.total)
                damage_dice = list(rec.dice)
                if natural == rules.CRIT_NATURAL:
                    damage *= 2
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
        self._save()
        return dict(pool)

    def use_ability(self, actor: str, item: str, ability: str, target: str | None = None,
                    purpose: str | None = None, spend: dict | None = None):
        """Play a card: spend its ability's dice-cost from the actor's pool and apply
        the effect. **Validates before mutating**, so a rejected play (not in hand, no
        such ability, or unaffordable) leaves the world unchanged — the same boundary as
        an impossible transfer.

        The cost is *committed* first (the dice are spent regardless of outcome — the
        tension of the economy). If the ability declares a ``check``, the effect is
        applied only on a success (else the optional ``fail_effect``). Returns the result.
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
        ab = find_ability(card, ability)
        if ab is None:
            self._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                  "rejected": True, "reason": "no such ability"})
            raise AbilityNotFoundError(actor, item, ability)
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
                self._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                      "rejected": True, "reason": "below requirement",
                                      "missing": short or extra_keys})
                raise UnaffordableError(actor, item, ability, short or extra_keys)
            commit = {k: int(declared.get(k, need)) for k, need in cost.items()}
        pool = dict(ent.data.get("pool") or {})
        missing = affordability_gaps(pool, commit)
        if missing:
            self._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                  "rejected": True, "reason": "unaffordable", "missing": missing})
            raise UnaffordableError(actor, item, ability, missing)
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
            rec = self.roll("1d20", actor=actor, purpose=purpose or f"{item}: {ability} gate")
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
        payload = {"actor": ent.id, "item": item, "ability": ability, "cost": commit,
                   "result": result, "effect": effect, "target": target}
        if breakdown is not None:
            payload["gate"] = breakdown
        if pending:
            payload["pending_attack"] = pending
        self.record_event("ability_used", payload)
        out = {"kind": "use_ability", "actor": actor, "item": item, "ability": ability,
               "cost": commit, "result": result, "target": target,
               **({"gate": breakdown} if breakdown else {}), **applied}
        if pending:
            out["pending_attack"] = pending
        self._results.append(out)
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
        # Environment: the current location's modifiers (fog, smoke, low light, ...).
        env: dict = {}
        loc_id = self.campaign.current_location
        if loc_id:
            loc = self.campaign.entity(loc_id)
            if loc is not None:
                env = loc.data.get("modifies", {}) or {}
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
                old = actor_ent.data.get("sanity", 0)
                actor_ent.data["sanity"] = old + int(val)
                self.record_event("sanity", {"entity": actor_ent.id, "from": old,
                                             "to": actor_ent.data["sanity"]})
                out["sanity"] = actor_ent.data["sanity"]
            elif key == "grant":
                items = val if isinstance(val, list) else [val]
                for it in items:
                    self.add_item(actor_ent.name, it)
                out["granted"] = items
            elif key == "journal":
                text = val if isinstance(val, str) else (val or {}).get("text", str(val))
                self.record_fact("character", text, [actor_ent.id])
                out["journal"] = text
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

    def _scene(self, ent: Entity) -> dict:
        """The player's knowledge of the current scene. Missing means 'just arrived'."""
        scene = ent.data.get("scene")
        if not isinstance(scene, dict):
            scene = {}
            ent.data["scene"] = scene
        scene.setdefault("revealed", [])
        scene.setdefault("captain", "here")
        scene.setdefault("threat", False)
        return scene

    def _here_objects(self) -> list:
        here = self.campaign.current_location
        return [e for e in self.campaign.entities.values()
                if e.kind == "object" and e.data.get("at") == here]

    def _here_features(self) -> list:
        here = self.campaign.entities.get(self.campaign.current_location)
        if here is None:
            return []
        return [f for f in (here.data.get("features") or []) if isinstance(f, dict)]

    def look(self, actor: str = "pc") -> dict:
        """Spend one Vision and roll to make out the place.

        A failure reveals nothing. A partial reveals the nearest place, and only
        what is sitting in the open there. A success reveals the places. It does
        not empty every tucked item into the player's hands.
        """
        ent = self._resolve(actor)
        if not ent.alive():
            raise ActorDownError(actor)
        scene = self._scene(ent)
        if scene.get("captain") == "escaped":
            raise EngineError("the boat has already left the dock")
        pool = dict(ent.data.get("pool") or {})
        if int(pool.get("Vision", 0) or 0) < 1:
            raise UnaffordableError(actor, "the dock", "look", ["Vision"])
        pool["Vision"] = int(pool["Vision"]) - 1
        if pool["Vision"] <= 0:
            del pool["Vision"]
        ent.data["pool"] = pool
        check = {"ability": "Vision", "dc": 12, "tag": "perception", "partial": 3}
        gate = self._build_gate(ent, None, check, {"Vision": 1})
        rec = self.roll("1d20", actor=actor, purpose="look into the fog")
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
        if res.outcome == "fail" and not seen:
            scene["sight"] = "none"
        elif still:
            scene["sight"] = "partial"
        else:
            scene["sight"] = "all"
        if res.outcome == "fail":
            note = "Failure. The fog stays shut. You cannot make out what is here."
        elif not found_places:
            note = "You see nothing you had not already made out."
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
        scene = self._scene(ent)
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
        scene = self._scene(ent)
        if scene.get("captain") == "escaped":
            raise EngineError("the captain has already taken you off the dock")
        if scene.get("captain") == "left":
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
        scene = self._scene(ent)
        if scene.get("captain") != "here":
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
        scene = self._scene(ent)
        if scene.get("captain") == "escaped":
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
        ent.data["proficiency"] = proficiency_from_dice(built)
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
        ent.data["proficiency"] = proficiency_from_dice(ent.data["dice"])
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
    def set_location(self, location: str) -> None:
        self.campaign.current_location = location
        self.record_event("move", {"to": location})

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
