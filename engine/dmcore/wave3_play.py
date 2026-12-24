"""Seated wave 3 procedures for d20, Fifth, Fourth, OSR, Tiny, ICRPG, GURPS, and ORE.

Each document is authored data. Costs, dice, thresholds, and consequences live
on the procedure. Catalog campaigns stay Python builtins. A refused action
leaves state unchanged. Historical pins are not rewritten.
"""

from __future__ import annotations

from .blank_play import CHECK_ABILITY, CHECK_SKILL, CHECK_STAT
from .procedures import construct, document

SAVE_ABILITY = "WIS"
ATTACK_ABILITY = "STR"
DODGE_STAT = "Dodge"
OPEN_LOCKS = "Open Locks"
ORE_POOL = 4


def _player(row: dict) -> dict:
    row["player_action"] = True
    return row


def _mark_on_success() -> list:
    return [
        {"op": "branch", "when": {"ref": "success"}, "then": [
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
        ]},
        {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
        {"op": "commit"},
    ]


def _d20_plus(bonus_ref: str) -> list:
    return [
        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
        {"op": "set", "name": "natural", "type": "number", "value": {
            "read": "die", "reading": "sum",
        }},
        {"op": "set", "name": "total", "type": "number", "value": {
            "calc": "add", "of": [{"ref": "natural"}, {"ref": bonus_ref}],
        }},
    ]


def _meet(right: dict) -> list:
    return [
        {"op": "compare", "as": "margin", "left": {"ref": "total"}, "right": right},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
    ]


def _nat_attack() -> list:
    """Natural 1 misses. Natural 20 hits. Otherwise the total meets the AC."""
    return [
        {"op": "branch", "when": {
            "calc": "eq", "of": [{"ref": "natural"}, {"lit": 1}],
        }, "then": [
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"lit": False, "type": "boolean"}},
        ]},
        {"op": "branch", "when": {
            "calc": "eq", "of": [{"ref": "natural"}, {"lit": 20}],
        }, "then": [
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"lit": True, "type": "boolean"}},
        ]},
    ]


def _wound_other(amount_ref: str) -> list:
    return [
        {"op": "set", "name": "loss", "type": "number", "value": {
            "calc": "sub", "of": [{"lit": 0}, {"ref": amount_ref}],
        }},
        {"op": "adjust", "resource": "hp", "target": "other",
         "amount": {"ref": "loss"}},
    ]


_CHECK_OUTPUTS = [
    {"name": "total", "type": "number"},
    {"name": "success", "type": "boolean"},
    {"name": "mark", "type": "number"},
]


def d20_wave3_document(*, target: int = 15, ac: int = 15) -> dict:
    """d20 save, attack, take 20, initiative, daily slot, and a wound.

    Save and take 20 add this seat's Wisdom. Attack adds Strength against the
    authored AC. Natural 1 misses and natural 20 hits. A hit then wounds the
    other seat by one. A miss leaves that seat's hit points. Spending a daily
    slot is refused at zero. Initiative writes the total and does not change
    hit points. Take 10 stays on its earlier document. Opportunity stays a
    catalog helper.
    """
    save = _player(construct(
        "save", "Save",
        [
            *_d20_plus("resource.modifier"),
            *_meet({"ref": "value.target"}),
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    take20 = _player(construct(
        "take20", "Take 20",
        [
            {"op": "set", "name": "natural", "type": "number", "value": {"lit": 20}},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [{"ref": "natural"}, {"ref": "resource.modifier"}],
            }},
            *_meet({"ref": "value.target"}),
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    initiative = _player(construct(
        "initiative", "Initiative",
        [
            *_d20_plus("resource.modifier"),
            {"op": "adjust", "resource": "order", "set": {"ref": "total"}},
            {"op": "set", "name": "order", "type": "number",
             "value": {"ref": "resource.order"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "order", "type": "number"},
        ],
    ))
    spend_slot = _player(construct(
        "spend_slot", "Spend a daily slot",
        [
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "slots", "type": "number",
             "value": {"ref": "resource.slots"}},
            {"op": "commit"},
        ],
        cost=[{"resource": "slots", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.slots"}, {"lit": 1}]},
        outputs=[
            {"name": "mark", "type": "number"},
            {"name": "slots", "type": "number"},
        ],
    ))
    attack = _player(construct(
        "attack", "Attack",
        [
            *_d20_plus("resource.to_hit"),
            *_meet({"ref": "value.ac"}),
            *_nat_attack(),
            {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 0}},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 1}},
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
                *_wound_other("dealt"),
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "dealt", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    ))
    return document(
        [save, take20, initiative, spend_slot, attack],
        revision="m2-d20-wave3",
        resources=[
            {"id": "modifier", "label": "Wisdom", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": SAVE_ABILITY}},
            {"id": "to_hit", "label": "Attack", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": ATTACK_ABILITY}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "order", "label": "Initiative", "min": 0, "max": 40,
             "initial": 0, "owner": "personal"},
            {"id": "slots", "label": "Daily slots", "min": 0, "max": 9,
             "initial": 1, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal", "other_write": True},
        ],
        values=[
            {"id": "target", "label": "Difficulty", "type": "number", "initial": int(target)},
            {"id": "ac", "label": "Armour", "type": "number", "initial": int(ac)},
        ],
    )


def fifth_wave3_document(*, ac: int = 15, damage: int = 12) -> dict:
    """Fifth attack, death save, concentration, hit die, and rest.

    Attack adds this seat's Strength. Natural 20 hits and natural 1 misses. A
    hit wounds the other seat by one. A death save succeeds on 10 or higher.
    Concentration meets max(10, half the authored damage). Spending a hit die
    heals one hit point and is refused at zero. A rest restores one spent hit
    die and is refused when none were spent. Advantage stays on its earlier
    document.
    """
    attack = _player(construct(
        "attack", "Attack",
        [
            *_d20_plus("resource.to_hit"),
            *_meet({"ref": "value.ac"}),
            *_nat_attack(),
            {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 0}},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 1}},
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
                *_wound_other("dealt"),
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "dealt", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    ))
    death = _player(construct(
        "death_save", "Death save",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            *_meet({"lit": 10}),
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    concentration = _player(construct(
        "concentration", "Concentration",
        [
            {"op": "set", "name": "half", "type": "number", "value": {
                "calc": "div", "round": "floor",
                "of": [{"ref": "value.damage"}, {"lit": 2}],
            }},
            {"op": "set", "name": "dc", "type": "number", "value": {
                "calc": "max", "of": [{"lit": 10}, {"ref": "half"}],
            }},
            *_d20_plus("resource.modifier"),
            *_meet({"ref": "dc"}),
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS + [{"name": "dc", "type": "number"}],
    ))
    hit_die = _player(construct(
        "spend_hit_die", "Spend a hit die",
        [
            {"op": "adjust", "resource": "hp", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "spent_dice", "amount": {"lit": 1}},
            {"op": "set", "name": "hp", "type": "number", "value": {"ref": "resource.hp"}},
            {"op": "commit"},
        ],
        cost=[{"resource": "hit_dice", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.hit_dice"}, {"lit": 1}]},
        outputs=[{"name": "hp", "type": "number"}],
    ))
    rest = _player(construct(
        "rest", "Rest",
        [
            {"op": "adjust", "resource": "hit_dice", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "spent_dice", "amount": {"lit": -1}},
            {"op": "set", "name": "hit_dice", "type": "number",
             "value": {"ref": "resource.hit_dice"}},
            {"op": "commit"},
        ],
        available={"calc": "gte", "of": [{"ref": "resource.spent_dice"}, {"lit": 1}]},
        outputs=[{"name": "hit_dice", "type": "number"}],
    ))
    return document(
        [attack, death, concentration, hit_die, rest],
        revision="m2-fifth-wave3",
        resources=[
            {"id": "modifier", "label": "Wisdom", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": CHECK_ABILITY}},
            {"id": "to_hit", "label": "Attack", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": ATTACK_ABILITY}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hit_dice", "label": "Hit dice", "min": 0, "max": 9,
             "initial": 1, "owner": "personal"},
            {"id": "spent_dice", "label": "Spent hit dice", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal", "other_write": True},
        ],
        values=[
            {"id": "ac", "label": "Armour", "type": "number", "initial": int(ac)},
            {"id": "damage", "label": "Damage taken", "type": "number",
             "initial": int(damage)},
        ],
    )


def fourth_wave3_document(*, defence: int = 15) -> dict:
    """Fourth attack, surge, bloodied, and skill challenge.

    Attack adds this seat's Wisdom against the authored defence. Natural 1
    misses. A hit wounds the other seat by one. A surge spends one recovery
    and heals a quarter of maximum hit points, at least one, and is refused
    at zero surges. Bloodied marks when current hit points are at or under
    half the maximum. A skill challenge adds one success and completes at the
    authored need. Skill checks stay on the earlier document. Draw Steel and
    Trespasser stay catalog labels.
    """
    attack = _player(construct(
        "attack", "Attack",
        [
            *_d20_plus("resource.modifier"),
            *_meet({"ref": "value.defence"}),
            {"op": "branch", "when": {
                "calc": "eq", "of": [{"ref": "natural"}, {"lit": 1}],
            }, "then": [
                {"op": "set", "name": "success", "type": "boolean",
                 "value": {"lit": False, "type": "boolean"}},
            ]},
            {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 0}},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 1}},
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
                *_wound_other("dealt"),
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "dealt", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    ))
    surge = _player(construct(
        "spend_surge", "Spend a surge",
        [
            {"op": "set", "name": "quarter", "type": "number", "value": {
                "calc": "div", "round": "floor",
                "of": [{"ref": "value.max_hp"}, {"lit": 4}],
            }},
            {"op": "set", "name": "heal", "type": "number", "value": {
                "calc": "max", "of": [{"lit": 1}, {"ref": "quarter"}],
            }},
            {"op": "adjust", "resource": "hp", "amount": {"ref": "heal"}},
            {"op": "set", "name": "hp", "type": "number", "value": {"ref": "resource.hp"}},
            {"op": "commit"},
        ],
        cost=[{"resource": "surges", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.surges"}, {"lit": 1}]},
        outputs=[
            {"name": "heal", "type": "number"},
            {"name": "hp", "type": "number"},
        ],
    ))
    bloodied = _player(construct(
        "bloodied", "Bloodied",
        [
            {"op": "set", "name": "half", "type": "number", "value": {
                "calc": "div", "round": "floor",
                "of": [{"ref": "value.max_hp"}, {"lit": 2}],
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "lte", "of": [{"ref": "resource.hp"}, {"ref": "half"}],
            }},
            *_mark_on_success(),
        ],
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    ))
    challenge = _player(construct(
        "skill_challenge", "Skill challenge",
        [
            {"op": "adjust", "resource": "successes", "amount": {"lit": 1}},
            {"op": "set", "name": "total", "type": "number",
             "value": {"ref": "resource.successes"}},
            *_meet({"ref": "value.need"}),
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    return document(
        [attack, surge, bloodied, challenge],
        revision="m2-fourth-wave3",
        resources=[
            {"id": "modifier", "label": "Bonus", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": CHECK_ABILITY}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "surges", "label": "Surges", "min": 0, "max": 9,
             "initial": 1, "owner": "personal"},
            {"id": "successes", "label": "Challenge successes", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 4, "owner": "personal", "other_write": True},
        ],
        values=[
            {"id": "defence", "label": "Defence", "type": "number",
             "initial": int(defence)},
            {"id": "max_hp", "label": "Maximum hit points", "type": "number",
             "initial": 10},
            {"id": "need", "label": "Successes needed", "type": "number",
             "initial": 2},
        ],
    )


def osr_wave3_document(*, attack_target: int = 15) -> dict:
    """OSR attack, torch, wandering, thief, and morale.

    Attack adds this seat's Strength. Natural 1 misses. A hit wounds the other
    seat by one. Lighting a torch spends one remaining turn and is refused at
    zero. Wandering appears on a 1. A thief roll succeeds at or under Open
    Locks. Morale holds when 2d6 is at or under the authored score. Save stays
    on the earlier document. Rations and arrows use the same spend shape as
    the torch.
    """
    attack = _player(construct(
        "attack", "Attack",
        [
            *_d20_plus("resource.to_hit"),
            *_meet({"ref": "value.attack_target"}),
            {"op": "branch", "when": {
                "calc": "eq", "of": [{"ref": "natural"}, {"lit": 1}],
            }, "then": [
                {"op": "set", "name": "success", "type": "boolean",
                 "value": {"lit": False, "type": "boolean"}},
            ]},
            {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 0}},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 1}},
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
                *_wound_other("dealt"),
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "dealt", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    ))
    torch = _player(construct(
        "torch", "Burn a torch turn",
        [
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            {"op": "set", "name": "torch", "type": "number",
             "value": {"ref": "resource.torch"}},
            {"op": "commit"},
        ],
        cost=[{"resource": "torch", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.torch"}, {"lit": 1}]},
        outputs=[{"name": "torch", "type": "number"}],
    ))
    wandering = _player(construct(
        "wandering", "Wandering check",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"lit": 1}, "lower_wins": True},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    thief = _player(construct(
        "thief", "Thief skill",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 100, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "resource.locks"}, "lower_wins": True},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    morale = _player(construct(
        "morale", "Morale",
        [
            {"op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.morale"}, "lower_wins": True},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    return document(
        [attack, torch, wandering, thief, morale],
        revision="m2-osr-wave3",
        resources=[
            {"id": "to_hit", "label": "Attack", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": ATTACK_ABILITY}},
            {"id": "locks", "label": "Open Locks", "min": 0, "max": 100,
             "initial": 0, "owner": "personal", "sheet": {"skill": OPEN_LOCKS}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "torch", "label": "Torch turns", "min": 0, "max": 24,
             "initial": 1, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal", "other_write": True},
        ],
        values=[
            {"id": "attack_target", "label": "Attack target", "type": "number",
             "initial": int(attack_target)},
            {"id": "morale", "label": "Morale", "type": "number", "initial": 7},
        ],
    )


def _tiny_roll(count: int, need: int) -> list:
    return [
        {"op": "roll", "as": "die", "count": {"lit": int(count)}, "sides": 6,
         "mode": "sum"},
        {"op": "set", "name": "total", "type": "number", "value": {
            "read": "die", "reading": "highest",
        }},
        {"op": "compare", "as": "margin", "left": {"ref": "total"},
         "right": {"lit": int(need)}},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
        *_mark_on_success(),
    ]


def tiny_wave3_document() -> dict:
    """Tiny advantage, disadvantage, evade, wound, and fallen.

    Advantage rolls 3d6 and keeps the highest. Disadvantage rolls 1d6. Evade
    is the ordinary 2d6 test against 5. A wound costs one hit point and is
    refused at zero. Fallen marks when hit points are zero. Traits stay
    fiction tags. The ordinary test and focus stay on the earlier document.
    """
    advantage = _player(construct(
        "advantage", "Advantage", _tiny_roll(3, 5), outputs=_CHECK_OUTPUTS,
    ))
    disadvantage = _player(construct(
        "disadvantage", "Disadvantage", _tiny_roll(1, 5), outputs=_CHECK_OUTPUTS,
    ))
    evade = _player(construct(
        "evade", "Evade", _tiny_roll(2, 5), outputs=_CHECK_OUTPUTS,
    ))
    wound = _player(construct(
        "wound", "Take a wound",
        [
            {"op": "adjust", "resource": "hp", "amount": {"lit": -1}},
            {"op": "set", "name": "hp", "type": "number", "value": {"ref": "resource.hp"}},
            {"op": "commit"},
        ],
        available={"calc": "gte", "of": [{"ref": "resource.hp"}, {"lit": 1}]},
        outputs=[{"name": "hp", "type": "number"}],
    ))
    fallen = _player(construct(
        "fallen", "Fallen",
        [
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "eq", "of": [{"ref": "resource.hp"}, {"lit": 0}],
            }},
            *_mark_on_success(),
        ],
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    ))
    return document(
        [advantage, disadvantage, evade, wound, fallen],
        revision="m2-tiny-wave3",
        resources=[
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 2, "owner": "personal"},
        ],
    )


def icrpg_wave3_document(*, target: int = 12, hp: int = 10) -> dict:
    """ICRPG hard, easy, effort, wear, and dying.

    Hard raises the room target by three. Easy lowers it by three. Both add
    this seat's DEX, and a natural 20 still succeeds. Effort rolls the
    authored die and always marks. Wear subtracts that effort from the other
    seat. Dying rolls a d6 for rounds left and is offered only at zero hit
    points. The ordinary attempt stays on the earlier document. Milestones
    stay catalog bookkeeping.
    """
    def attempt(shift: int) -> list:
        return [
            {"op": "set", "name": "need", "type": "number", "value": {
                "calc": "add", "of": [{"ref": "value.target"}, {"lit": int(shift)}],
            }},
            *_d20_plus("resource.stat"),
            *_meet({"ref": "need"}),
            {"op": "branch", "when": {
                "calc": "eq", "of": [{"ref": "natural"}, {"lit": 20}],
            }, "then": [
                {"op": "set", "name": "success", "type": "boolean",
                 "value": {"lit": True, "type": "boolean"}},
            ]},
            *_mark_on_success(),
        ]

    hard = _player(construct("hard", "Hard attempt", attempt(3), outputs=_CHECK_OUTPUTS))
    easy = _player(construct("easy", "Easy attempt", attempt(-3), outputs=_CHECK_OUTPUTS))
    effort = _player(construct(
        "effort", "Effort",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "adjust", "resource": "effort", "set": {"ref": "total"}},
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            {"op": "set", "name": "effort", "type": "number",
             "value": {"ref": "resource.effort"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "effort", "type": "number"},
        ],
    ))
    wear = _player(construct(
        "wear", "Wear",
        [
            *_wound_other("resource.effort"),
            {"op": "set", "name": "dealt", "type": "number",
             "value": {"ref": "resource.effort"}},
            {"op": "commit"},
        ],
        available={"calc": "gte", "of": [{"ref": "resource.effort"}, {"lit": 1}]},
        outputs=[{"name": "dealt", "type": "number"}],
    ))
    dying = _player(construct(
        "dying", "Dying",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "adjust", "resource": "rounds", "set": {"ref": "total"}},
            {"op": "set", "name": "rounds", "type": "number",
             "value": {"ref": "resource.rounds"}},
            {"op": "commit"},
        ],
        available={"calc": "eq", "of": [{"ref": "resource.hp"}, {"lit": 0}]},
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "rounds", "type": "number"},
        ],
    ))
    return document(
        [hard, easy, effort, wear, dying],
        revision="m2-icrpg-wave3",
        resources=[
            {"id": "stat", "label": "DEX", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"stat": CHECK_STAT}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "effort", "label": "Effort", "min": 0, "max": 20,
             "initial": 0, "owner": "personal"},
            {"id": "rounds", "label": "Dying rounds", "min": 0, "max": 6,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": int(hp), "owner": "personal", "other_write": True},
        ],
        values=[
            {"id": "target", "label": "Room target", "type": "number",
             "initial": int(target)},
        ],
    )


def gurps_wave3_document() -> dict:
    """GURPS defence, contest, injury after DR, fatigue, and character points.

    Defence rolls 3d6 at or under this seat's Dodge. A contest rolls both
    seats and the larger margin wins. Injury subtracts authored DR from the
    authored blow, then wounds the other seat, with a penetrating blow dealing
    at least one. Fatigue spend is refused when none remain. Awarding a point
    raises this seat's points. The success roll stays on the earlier document.
    """
    defense = _player(construct(
        "defense", "Active defence",
        [
            {"op": "roll", "as": "die", "count": {"lit": 3}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "resource.dodge"}, "lower_wins": True},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {
                "calc": "eq", "of": [{"ref": "total"}, {"lit": 18}],
            }, "then": [
                {"op": "set", "name": "success", "type": "boolean",
                 "value": {"lit": False, "type": "boolean"}},
            ]},
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    contest = _player(construct(
        "contest", "Quick contest",
        [
            {"op": "roll", "as": "ours", "count": {"lit": 3}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "ours_total", "type": "number", "value": {
                "read": "ours", "reading": "sum",
            }},
            {"op": "compare", "as": "ours_margin", "left": {"ref": "ours_total"},
             "right": {"ref": "resource.skill"}, "lower_wins": True},
            {"op": "roll", "as": "theirs", "count": {"lit": 3}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "theirs_total", "type": "number", "value": {
                "read": "theirs", "reading": "sum",
            }},
            {"op": "compare", "as": "theirs_margin", "left": {"ref": "theirs_total"},
             "right": {"ref": "aim.resource.skill"}, "lower_wins": True},
            {"op": "compare", "as": "margin", "left": {"ref": "ours_margin"},
             "right": {"ref": "theirs_margin"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "total", "type": "number",
             "value": {"ref": "ours_total"}},
            *_mark_on_success(),
        ],
        outputs=_CHECK_OUTPUTS,
    ))
    injury = _player(construct(
        "injury", "Injury after DR",
        [
            {"op": "set", "name": "penetrating", "type": "number", "value": {
                "calc": "max", "of": [
                    {"lit": 0},
                    {"calc": "sub", "of": [
                        {"ref": "value.blow"}, {"ref": "value.dr"},
                    ]},
                ],
            }},
            {"op": "set", "name": "dealt", "type": "number",
             "value": {"ref": "penetrating"}},
            {"op": "branch", "when": {
                "calc": "gte", "of": [{"ref": "penetrating"}, {"lit": 1}],
            }, "then": [
                {"op": "set", "name": "dealt", "type": "number", "value": {
                    "calc": "max", "of": [{"lit": 1}, {"ref": "penetrating"}],
                }},
                *_wound_other("dealt"),
            ]},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "dealt"}, {"lit": 1}],
            }},
            *_mark_on_success(),
        ],
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
            {"name": "dealt", "type": "number"},
        ],
    ))
    fatigue = _player(construct(
        "spend_fp", "Spend fatigue",
        [
            {"op": "set", "name": "fp", "type": "number",
             "value": {"ref": "resource.fp"}},
            {"op": "commit"},
        ],
        cost=[{"resource": "fp", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.fp"}, {"lit": 1}]},
        outputs=[{"name": "fp", "type": "number"}],
    ))
    points = _player(construct(
        "award_points", "Award a character point",
        [
            {"op": "adjust", "resource": "points", "amount": {"lit": 1}},
            {"op": "set", "name": "points", "type": "number",
             "value": {"ref": "resource.points"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "points", "type": "number"}],
    ))
    return document(
        [defense, contest, injury, fatigue, points],
        revision="m2-gurps-wave3",
        resources=[
            {"id": "skill", "label": "Guns", "min": 0, "max": 30,
             "initial": 10, "owner": "personal", "sheet": {"skill": CHECK_SKILL}},
            {"id": "dodge", "label": "Dodge", "min": 0, "max": 30,
             "initial": 0, "owner": "personal", "sheet": {"stat": DODGE_STAT}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "fp", "label": "Fatigue", "min": 0, "max": 99,
             "initial": 1, "owner": "personal"},
            {"id": "points", "label": "Character points", "min": 0, "max": 99,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal", "other_write": True},
        ],
        values=[
            {"id": "blow", "label": "Blow", "type": "number", "initial": 6},
            {"id": "dr", "label": "Damage resistance", "type": "number", "initial": 2},
        ],
    )


def ore_wave3_document(*, difficulty: int = 5) -> dict:
    """ORE strike, shock, killing, and buying a die.

    Strike rolls the authored pool. Width is damage and height is the set
    face. A set at the difficulty wounds the other seat by that width. Shock
    fills one box. When the location is full of shock, further shock becomes
    killing. Killing upgrades a shock box first. Buying a die spends one
    experience and raises the pool, refused at zero experience. Resolve stays
    on the earlier document.
    """
    strike = _player(construct(
        "strike", "Strike",
        [
            {"op": "roll", "as": "die", "count": {"ref": "resource.pool"},
             "sides": 10, "mode": "sum"},
            {"op": "set", "name": "width", "type": "number", "value": {
                "read": "die", "reading": "width", "at": {"ref": "value.difficulty"},
            }},
            {"op": "set", "name": "height", "type": "number", "value": {
                "read": "die", "reading": "height", "at": {"ref": "value.difficulty"},
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "width"}, {"lit": 2}],
            }},
            {"op": "set", "name": "dealt", "type": "number", "value": {"lit": 0}},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "set", "name": "dealt", "type": "number",
                 "value": {"ref": "width"}},
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
                *_wound_other("dealt"),
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "width", "type": "number"},
            {"name": "height", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "dealt", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    ))
    shock = _player(construct(
        "shock", "Shock",
        [
            {"op": "set", "name": "filled", "type": "number", "value": {
                "calc": "add", "of": [
                    {"ref": "resource.shock"}, {"ref": "resource.killing"},
                ],
            }},
            {"op": "branch", "when": {
                "calc": "lt", "of": [{"ref": "filled"}, {"ref": "value.boxes"}],
            }, "then": [
                {"op": "adjust", "resource": "shock", "amount": {"lit": 1}},
            ], "else": [
                {"op": "branch", "when": {
                    "calc": "gte", "of": [{"ref": "resource.shock"}, {"lit": 1}],
                }, "then": [
                    {"op": "adjust", "resource": "shock", "amount": {"lit": -1}},
                    {"op": "adjust", "resource": "killing", "amount": {"lit": 1}},
                ]},
            ]},
            {"op": "set", "name": "shock", "type": "number",
             "value": {"ref": "resource.shock"}},
            {"op": "set", "name": "killing", "type": "number",
             "value": {"ref": "resource.killing"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "shock", "type": "number"},
            {"name": "killing", "type": "number"},
        ],
    ))
    killing = _player(construct(
        "killing", "Killing",
        [
            {"op": "branch", "when": {
                "calc": "gte", "of": [{"ref": "resource.shock"}, {"lit": 1}],
            }, "then": [
                {"op": "adjust", "resource": "shock", "amount": {"lit": -1}},
                {"op": "adjust", "resource": "killing", "amount": {"lit": 1}},
            ], "else": [
                {"op": "branch", "when": {
                    "calc": "lt",
                    "of": [{"ref": "resource.killing"}, {"ref": "value.boxes"}],
                }, "then": [
                    {"op": "adjust", "resource": "killing", "amount": {"lit": 1}},
                ]},
            ]},
            {"op": "set", "name": "shock", "type": "number",
             "value": {"ref": "resource.shock"}},
            {"op": "set", "name": "killing", "type": "number",
             "value": {"ref": "resource.killing"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "shock", "type": "number"},
            {"name": "killing", "type": "number"},
        ],
    ))
    buy = _player(construct(
        "buy_die", "Buy a die",
        [
            {"op": "adjust", "resource": "pool", "amount": {"lit": 1}},
            {"op": "set", "name": "pool", "type": "number",
             "value": {"ref": "resource.pool"}},
            {"op": "commit"},
        ],
        cost=[{"resource": "xp", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.xp"}, {"lit": 1}]},
        outputs=[{"name": "pool", "type": "number"}],
    ))
    return document(
        [strike, shock, killing, buy],
        revision="m2-ore-wave3",
        resources=[
            {"id": "pool", "label": "Pool", "min": 1, "max": 10,
             "initial": ORE_POOL, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "shock", "label": "Shock", "min": 0, "max": 10,
             "initial": 0, "owner": "personal"},
            {"id": "killing", "label": "Killing", "min": 0, "max": 10,
             "initial": 0, "owner": "personal"},
            {"id": "xp", "label": "Experience", "min": 0, "max": 20,
             "initial": 1, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal", "other_write": True},
        ],
        values=[
            {"id": "difficulty", "label": "Difficulty", "type": "number",
             "initial": int(difficulty)},
            {"id": "boxes", "label": "Location boxes", "type": "number",
             "initial": 2},
        ],
    )


DOCUMENTS = {
    "d20": d20_wave3_document,
    "fifth": fifth_wave3_document,
    "fourth": fourth_wave3_document,
    "osr": osr_wave3_document,
    "tiny": tiny_wave3_document,
    "icrpg": icrpg_wave3_document,
    "gurps": gurps_wave3_document,
    "ore": ore_wave3_document,
}
