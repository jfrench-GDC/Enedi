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

from .dice import Roller, normalise_face
from .gate import Gate, modifier_for
from . import rules
from .state import (
    Campaign, StateStore, Entity, RollRecord, EventRecord, new_id, now,
)


# --------------------------------------------------------------------------- #
# Errors — each is a *rejected* action, surfaced to the GM so they can narrate it
# --------------------------------------------------------------------------- #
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
        full = f"{formula}+{mod}" if mod > 0 else (f"{formula}{mod}" if mod < 0 else formula)
        rec = self.roll(full, actor=actor, purpose=purpose or f"{ability} check vs DC {dc}")
        natural = sum(rec.dice)
        outcome = rules.resolve_check(natural, mod, dc)
        rec.outcome = "success" if outcome.success else "fail"
        self._results.append(
            {"kind": "check", "ability": ability, "dc": dc, "result": outcome.to_dict()}
        )
        return outcome

    # -- combat --
    def attack(self, attacker: str, target: str, damage_formula: str | None = None,
               purpose: str | None = None):
        """Resolve one attack: to-hit vs AC, then (on a hit) apply damage.

        Uses the attacker's ``damage`` field by default. Returns an
        :class:`rules.AttackOutcome`. A natural 1 always misses; a natural 20
        always hits and doubles damage.
        """
        atk = self._resolve(attacker)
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
        self._results.append(
            {"kind": "attack", "attacker": attacker, "target": target, "result": outcome.to_dict()}
        )
        return outcome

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
                    purpose: str | None = None):
        """Play a card: spend its ability's dice-cost from the actor's pool and apply
        the effect. **Validates before mutating**, so a rejected play (not in hand, no
        such ability, or unaffordable) leaves the world unchanged — the same boundary as
        an impossible transfer.

        The cost is *committed* first (the dice are spent regardless of outcome — the
        tension of the economy). If the ability declares a ``check``, the effect is
        applied only on a success (else the optional ``fail_effect``). Returns the result.
        """
        ent = self._resolve(actor)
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
        cost = dict(ab.get("cost") or {})
        pool = dict(ent.data.get("pool") or {})
        missing = affordability_gaps(pool, cost)
        if missing:
            self._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                  "rejected": True, "reason": "unaffordable", "missing": missing})
            raise UnaffordableError(actor, item, ability, missing)
        # Commit the cost: the dice are spent whether the attempt succeeds or not.
        for attr, n in cost.items():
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
        if check:
            gate = self._build_gate(ent, target, check, cost)
            rec = self.roll("1d20", actor=actor, purpose=purpose or f"{item}: {ability} gate")
            natural = sum(rec.dice)
            res = gate.resolve(natural)
            result = res.outcome  # "success" | "partial" | "fail"
            effect = self._effect_for(ab, result)
            breakdown = gate.breakdown(natural)
            rec.outcome = result
        else:
            result = "done"
            effect = dict(ab.get("effect") or {})
            breakdown = None
        applied = self._apply_effect(ent, target, effect)
        payload = {"actor": ent.id, "item": item, "ability": ability, "cost": cost,
                   "result": result, "effect": effect, "target": target}
        if breakdown is not None:
            payload["gate"] = breakdown
        self.record_event("ability_used", payload)
        self._results.append(
            {"kind": "use_ability", "actor": actor, "item": item, "ability": ability,
             "cost": cost, "result": result, "target": target,
             **({"gate": breakdown} if breakdown else {}), **applied})
        self._save()
        return self._results[-1]

    # -- the situational gate (decision D-013 / open question O-019) --
    def _build_gate(self, actor_ent, target_ref, check, cost) -> "Gate":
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
                    proficiency=prof, partial=partial, spent=spent)

    @staticmethod
    def _effect_for(ab: dict, result: str) -> dict:
        """Which effect a gate outcome fires: success -> effect, partial ->
        partial_effect (or nothing), fail -> fail_effect (or nothing). The dice are
        committed either way, so even a miss *costs* the spend."""
        if result == "success":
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
        ent.data.setdefault("inventory", []).append(item)
        self.record_event("item_granted", {"entity": ent.id, "item": item})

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
