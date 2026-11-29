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

from .dice import Roller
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
