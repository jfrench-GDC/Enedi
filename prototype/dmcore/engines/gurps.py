"""GURPS: roll 3d6 at or under effective skill; margin is skill − roll.

Party YAML keys used by this engine:
  attributes  — ST, DX, IQ, HT (and any named attribute roll)
  skills      — skill name → effective level
  stats       — secondary: Will, Per, Basic Speed, Basic Move, Dodge, Parry, Block, DR
  hp / max_hp — hit points (also readable from stats.HP)
  fp          — fatigue points (optional; also stats.FP)

3–4 are always critical successes. 18 is always a critical failure.
17 is a critical failure when skill ≤ 15. Failure by 10+ is a critical failure.
High skill also crits on 5 (skill ≥ 15) and 6 (skill ≥ 16).

Deferred (runs=False):
  advantages / disadvantages — character-point buys are author-time sheet text
  growth.points — awarding/spending character points is campaign bookkeeping, not a roll
  scene.enemy — enemies use the same sheet; scenario encounter HP already covers foes
"""
from __future__ import annotations

from .common import Outcome

# Wounding multipliers applied after DR (Basic Set injury types).
WOUND = {
    "cr": 1.0, "crushing": 1.0,
    "cut": 1.5, "cutting": 1.5,
    "imp": 2.0, "impaling": 2.0,
    "pi-": 0.5, "small piercing": 0.5,
    "pi": 1.0, "piercing": 1.0,
    "pi+": 1.5, "large piercing": 1.5,
    "pi++": 2.0, "huge piercing": 2.0,
    "burn": 1.0, "burning": 1.0,
    "cor": 1.0, "corrosion": 1.0,
    "tox": 1.0, "toxic": 1.0,
    "fat": 1.0, "fatigue": 1.0,
}

DEFENSES = ("dodge", "parry", "block", "defense")


def _faces3(dice: list[int]) -> list[int]:
    faces = [max(1, min(6, int(d))) for d in dice]
    while len(faces) < 3:
        faces.append(1)
    return faces[:3]


def grade(roll: int, skill: int) -> str:
    """Critical / success / fail reading for one 3d6 total vs effective skill."""
    roll = int(roll)
    skill = int(skill)
    if roll <= 4:
        return "critical"
    if roll == 18:
        return "critical-fail"
    if roll == 17 and skill <= 15:
        return "critical-fail"
    if skill >= 16 and roll <= 6:
        return "critical"
    if skill >= 15 and roll <= 5:
        return "critical"
    if roll <= skill:
        return "success"
    # Any failure by 10 or more is a critical failure.
    if (roll - skill) >= 10:
        return "critical-fail"
    return "fail"


def critical(roll: int, skill: int) -> str:
    """Alias for :func:`grade` — the book's critical reading table."""
    return grade(roll, skill)


def margin(skill: int, roll: int) -> int:
    """Skill less the roll: positive is success margin, negative is failure."""
    return int(skill) - int(roll)


def success_roll(dice: list[int], skill: int) -> Outcome:
    faces = _faces3(dice)
    roll = sum(faces)
    skill = int(skill)
    level = grade(roll, skill)
    success = level in ("success", "critical")
    return Outcome(
        success=success, natural=roll, total=roll, modifier=skill,
        difficulty=skill, level=level, margin=margin(skill, roll),
        detail={"dice": faces, "skill": skill},
    )


def contest(a_dice: list[int], a_skill: int, b_dice: list[int], b_skill: int) -> Outcome:
    """Quick contest: both roll; the larger margin wins (ties stay ties)."""
    a = success_roll(a_dice, a_skill)
    b = success_roll(b_dice, b_skill)
    if a.success and not b.success:
        winner = "a"
    elif b.success and not a.success:
        winner = "b"
    elif a.margin != b.margin:
        winner = "a" if a.margin > b.margin else "b"
    else:
        winner = "tie"
    return Outcome(
        success=winner == "a", natural=a.natural, total=a.total, modifier=a_skill,
        difficulty=a_skill, level=winner, margin=a.margin - b.margin,
        detail={"a": a.to_dict(), "b": b.to_dict(), "winner": winner},
    )


def defense(dice: list[int], score: int, *, kind: str = "dodge") -> Outcome:
    """Active defense: 3d6 at or under Dodge, Parry, or Block."""
    label = str(kind or "dodge").lower()
    if label not in DEFENSES:
        label = "dodge"
    out = success_roll(dice, score)
    detail = dict(out.detail)
    detail["defense"] = "defense" if label == "defense" else label
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=out.difficulty, level=out.level,
        margin=out.margin, detail=detail,
    )


def damage_after_dr(damage: int, dr: int = 0, wound: str = "cr") -> Outcome:
    """Apply DR, then the wounding multiplier; penetrating blows do at least 1.

    ``damage`` is the rolled weapon total (caller sums dice). Injury is floored.
    """
    raw = max(0, int(damage))
    armor = max(0, int(dr))
    penetrating = max(0, raw - armor)
    key = str(wound or "cr").strip().lower()
    mult = float(WOUND.get(key, 1.0))
    if penetrating <= 0:
        injury = 0
    else:
        injury = int(penetrating * mult)  # floor toward zero
        if injury < 1:
            injury = 1
    return Outcome(
        success=injury > 0, natural=raw, total=injury, modifier=armor,
        difficulty=key, level="injury" if injury else "stopped",
        margin=injury,
        detail={
            "damage": raw, "dr": armor, "penetrating": penetrating,
            "wound": key, "multiplier": mult, "injury": injury,
        },
    )


def hp_effects(hp: int, max_hp: int) -> dict:
    """Hit-point track consequences (half move/dodge, HT checks, death)."""
    hp = int(hp)
    max_hp = max(1, int(max_hp))
    third = max(1, max_hp // 3)
    return {
        "hp": hp,
        "max_hp": max_hp,
        "half_move_dodge": hp < third and hp > 0,
        "consciousness_check": hp <= 0,
        "death_check": hp <= -max_hp,
        "dead": hp <= -5 * max_hp,
    }


def spend_fp(fp: int, cost: int) -> dict:
    """Fatigue spend for effort or spells. Remaining floors at 0."""
    fp = int(fp)
    cost = max(0, int(cost))
    paid = min(fp, cost)
    return {"fp": max(0, fp - paid), "spent": paid, "short": cost - paid}


def turn_order(entries: list[dict]) -> list[dict]:
    """One-second turns: order combatants by Basic Speed (highest first).

    Each entry needs ``id`` (or ``name``) and ``basic_speed`` (or ``speed``).
    Ties keep input order.
    """
    decorated = []
    for i, row in enumerate(entries or []):
        speed = row.get("basic_speed", row.get("speed", 0))
        try:
            speed = float(speed)
        except (TypeError, ValueError):
            speed = 0.0
        decorated.append((-speed, i, {
            "id": row.get("id") or row.get("name") or f"combatant-{i}",
            "basic_speed": speed,
            "name": row.get("name"),
        }))
    decorated.sort()
    return [item[2] for item in decorated]
