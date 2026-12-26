"""Every ruleset's procedures, matching the engine that already runs it.

A procedure names the check, the cost, and the numbers it passes on. Counting
and comparisons call the same functions the table uses, so a Try It result is
the ruleset's result. An authored document on the ruleset still wins.
"""

from __future__ import annotations

from .engines.common import Outcome
from .procedures import construct, document


def parts(result) -> tuple:
    """Success, total, margin, and level from an engine result."""
    if isinstance(result, bool):
        return result, int(result), int(result), ""
    if isinstance(result, int):
        return True, result, result, ""
    if isinstance(result, dict):
        success = bool(result.get("success", result.get("ok", result.get("hit", True))))
        total = result.get("total", result.get("stress", result.get("absorbed", result.get("damage", 0))))
        margin = result.get("margin", result.get("remaining", result.get("trauma", 0)))
        level = str(result.get("level") or "")
        return success, _int(total), _int(margin), level
    if hasattr(result, "to_dict") and not isinstance(result, Outcome):
        return parts(result.to_dict())
    success = bool(getattr(result, "success", False))
    total = getattr(result, "total", 0)
    margin = getattr(result, "margin", 0)
    level = str(getattr(result, "level", "") or "")
    return success, _int(total), _int(margin), level


def _int(value) -> int:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return 1 if value else 0
    return int(value)


def _o(success, total=0, margin=0, *, level="", natural=0, difficulty=0) -> Outcome:
    return Outcome(
        success=bool(success), natural=_int(natural), total=_int(total),
        modifier=0, difficulty=difficulty, level=str(level or ""), margin=_int(margin),
    )


def resolve(family: str, call: str, faces: list, params: dict):
    """Run one published call. Faces are the dice the procedure just rolled."""
    key = (str(family or ""), str(call or ""))
    handler = _CALLS.get(key)
    if handler is None:
        from .mechanic_procedures import call_handler
        handler = call_handler(key[0], key[1])
    if handler is None:
        from .procedures import ProcedureError
        raise ProcedureError(f"missing reference {family}.{call}")
    return handler(list(faces or []), params or {})


def _face(faces, index=0, default=1) -> int:
    if index < len(faces):
        return int(faces[index])
    return int(default)


def _num(params, name, default=0) -> int:
    value = params.get(name, default)
    if isinstance(value, bool) or value is None or value == "":
        return int(default)
    return int(value)


def _flag(params, name) -> bool:
    return bool(params.get(name))


def _text(params, name, default="") -> str:
    value = params.get(name, default)
    if value is None or value == "":
        return default
    return str(value)


# --- engine calls -----------------------------------------------------------


def _dicebound_gate(faces, params):
    from .gate import Gate
    natural = _face(faces)
    tag = _text(params, "tag", "cut") or "cut"
    env_n = _num(params, "environment")
    resist_n = _num(params, "resist")
    gate = Gate(
        base=_num(params, "dc", 10),
        ability=_text(params, "ability", tag) or tag,
        tag=tag,
        environment={tag: env_n} if env_n else {},
        target={tag: resist_n} if resist_n else {},
        choice=_num(params, "choice"),
        per_point=_num(params, "per_point"),
        spent=_num(params, "spent"),
        proficiency=_num(params, "proficiency"),
        partial=_num(params, "partial"),
        excess=min(3, max(0, _num(params, "excess"))),
        omen=_num(params, "omen"),
    )
    out = gate.resolve(natural)
    return _o(
        out.outcome in ("crit", "success", "partial"), out.total, out.total - out.dc,
        level=out.outcome, natural=natural, difficulty=out.dc,
    )


def _attack_outcome(natural, to_hit, ac, params=None):
    from .rules import resolve_attack
    extra = {}
    params = params or {}
    if "crit_natural" in params:
        extra["crit_on"] = _num(params, "crit_natural")
    if "fumble_natural" in params:
        extra["fumble_on"] = _num(params, "fumble_natural")
    if "crit_multiplier" in params:
        extra["crit_multiplier"] = _num(params, "crit_multiplier")
    if "damage" in params:
        extra["damage_total"] = _num(params, "damage")
    out = resolve_attack(int(natural), int(to_hit), int(ac), **extra)
    level = "critical" if out.critical else "fumble" if out.fumble else "hit" if out.hit else "miss"
    return _o(out.hit, out.total, out.damage if "damage" in params else out.total - out.ac,
              level=level, natural=natural, difficulty=out.ac)


def _plain_check(faces, params):
    from .rules import resolve_check
    natural = _face(faces)
    out = resolve_check(natural, _num(params, "modifier"), _num(params, "dc", 10))
    total = natural + out.modifier
    return _o(out.success, total, total - out.dc, level="success" if out.success else "fail",
              natural=natural, difficulty=out.dc)


def _fudge(faces):
    """4d3 faces 1–3 become Fudge −1, 0, +1."""
    mapped = [int(face) - 2 for face in faces]
    while len(mapped) < 4:
        mapped.append(0)
    return mapped[:4]


def _calls() -> dict:
    from . import coc
    from .engines import (
        amber, brp, d20sys, fate, fifth, fitd, fourth, gumshoe, gurps, icrpg,
        ore, osr, pool, quorum, storyteller, tiny,
    )

    def storyteller_health(faces, params):
        pen = storyteller.health_penalty(_num(params, "marked"))
        if pen is None:
            return _o(False, 0, -1, level="incapacitated")
        return _o(True, pen, pen, level=storyteller.health_level_name(_num(params, "marked")))

    def storyteller_initiative(faces, params):
        return storyteller.initiative_result(_face(faces), _num(params, "bonus"), ["Dexterity", "Wits"])

    def storyteller_soak(faces, params):
        return storyteller.soak([int(face) for face in faces], difficulty=_num(params, "difficulty", 6))

    def brp_check(faces, params):
        return brp.resolve(
            _face(faces), _num(params, "value"), _text(params, "difficulty", "regular"),
            critical=_num(params, "critical_roll", 1),
            fumble=_num(params, "fumble_roll", 100),
            fumble_from=_num(params, "fumble_from", 96),
            fumble_below=_num(params, "fumble_below", 50),
            hard=_num(params, "hard_div", 2),
            extreme=_num(params, "extreme_div", 5),
        )

    def fifth_check(faces, params, *, advantage=False, disadvantage=False):
        other = _face(faces, 1) if len(faces) > 1 else None
        return fifth.check(
            _face(faces), _num(params, "modifier"), _num(params, "dc", 10),
            advantage=advantage, disadvantage=disadvantage, other=other,
        )

    def fifth_attack(faces, params, *, advantage=False, disadvantage=False):
        other = _face(faces, 1) if len(faces) > 1 else None
        return fifth.attack(
            _face(faces), _num(params, "modifier"), _num(params, "ac", 10),
            advantage=advantage, disadvantage=disadvantage, other=other,
        )

    return {
        ("dicebound", "gate"): _dicebound_gate,
        ("dicebound", "check"): _plain_check,
        ("dicebound", "attack"): lambda faces, params: _attack_outcome(
            _face(faces), _num(params, "to_hit"), _num(params, "ac", 10), params),
        ("dicebound", "boss"): lambda faces, params: _attack_outcome(
            max(int(face) for face in faces) if faces else 1,
            _num(params, "to_hit"), _num(params, "ac", 10), params),
        ("ember", "check"): _plain_check,
        ("ember", "attack"): lambda faces, params: _attack_outcome(
            _face(faces), _num(params, "to_hit"), _num(params, "ac", 10)),
        ("storyteller", "health"): storyteller_health,
        ("storyteller", "initiative"): storyteller_initiative,
        ("storyteller", "soak"): storyteller_soak,
        ("storyteller", "pool"): lambda faces, params: _o(
            True, storyteller.pool_size(_num(params, "attribute"), _num(params, "ability")), 0),
        ("storyteller", "willpower_spend"): lambda faces, params: storyteller.willpower_success(
            _num(params, "successes"), spent=_num(params, "spent", 1) or 1),
        ("brp", "check"): brp_check,
        ("brp", "percentile"): lambda faces, params: _o(
            True, coc.percentile(_num(params, "tens"), _num(params, "units")), 0),
        ("brp", "bonus"): lambda faces, params: _o(
            True, coc.choose_tens([_num(params, "tens"), _num(params, "extra")], bonus=1), 0),
        ("brp", "penalty"): lambda faces, params: _o(
            True, coc.choose_tens([_num(params, "tens"), _num(params, "extra")], penalty=1), 0),
        ("brp", "opposed"): lambda faces, params: _o(
            coc.opposed(
                _text(params, "a_level", "regular"), _num(params, "a_value"), _num(params, "a_roll"),
                _text(params, "b_level", "regular"), _num(params, "b_value"), _num(params, "b_roll"),
            ) == "a",
            0,
            0,
            level=coc.opposed(
                _text(params, "a_level", "regular"), _num(params, "a_value"), _num(params, "a_roll"),
                _text(params, "b_level", "regular"), _num(params, "b_value"), _num(params, "b_roll"),
            ),
        ),
        ("brp", "damage_bonus"): lambda faces, params: _o(
            True, coc.damage_bonus(_num(params, "strength"), _num(params, "size"))[1], 0,
            level=coc.damage_bonus(_num(params, "strength"), _num(params, "size"))[0]),
        ("brp", "temporary_insanity"): lambda faces, params: _o(
            coc.temporary_insanity(_num(params, "loss")), _num(params, "loss"), 0),
        ("brp", "indefinite_insanity"): lambda faces, params: _o(
            coc.indefinite_insanity(_num(params, "day_loss"), _num(params, "current")),
            _num(params, "current"), 0),
        ("brp", "skill_tick"): lambda faces, params: _o(
            coc.skill_tick_check(_face(faces), _num(params, "skill")), _face(faces), 0),
        ("brp", "skill_gain"): lambda faces, params: _o(
            True, coc.skill_tick_gain(_face(faces)), 0),
        ("brp", "defence"): lambda faces, params: _o(
            (who := coc.defence(
                _text(params, "a_level", "regular"), _num(params, "a_value"), _num(params, "a_roll"),
                _text(params, "b_level", "regular"), _num(params, "b_value"), _num(params, "b_roll"),
                mode=_text(params, "mode", "dodge"),
            )) == "defender",
            0, 0, level=who),
        ("d20", "check"): lambda faces, params: d20sys.check(
            _face(faces), _num(params, "modifier"), _num(params, "dc", 15)),
        ("d20", "save"): lambda faces, params: d20sys.save(
            _face(faces), _num(params, "modifier"), _num(params, "dc", 15)),
        ("d20", "attack"): lambda faces, params: d20sys.attack(
            _face(faces), _num(params, "modifier"), _num(params, "ac", 15),
            confirm=_num(params, "confirm") or None, threat=_num(params, "threat", 20) or 20),
        ("d20", "confirm"): lambda faces, params: d20sys.confirm_hit(
            _face(faces), _num(params, "modifier"), _num(params, "ac", 15)),
        ("d20", "take10"): lambda faces, params: d20sys.take10(_num(params, "modifier"), _num(params, "dc", 15)),
        ("d20", "take20"): lambda faces, params: d20sys.take20(_num(params, "modifier"), _num(params, "dc", 15)),
        ("d20", "damage"): lambda faces, params: d20sys.damage(
            _num(params, "dice", _face(faces)), _num(params, "modifier"), multiply=_num(params, "multiply", 1) or 1),
        ("d20", "initiative"): lambda faces, params: d20sys.initiative(_face(faces), _num(params, "modifier")),
        ("d20", "opportunity"): lambda faces, params: d20sys.opportunity(
            leaving_threatened=_flag(params, "leaving"), casting_in_threatened=_flag(params, "casting")),
        ("d20", "hit_points"): lambda faces, params: d20sys.hit_points(_num(params, "current")),
        ("d20", "ability_mod"): lambda faces, params: _o(True, d20sys.ability_mod(_num(params, "score", 10)), 0),
        ("fifth", "check"): lambda faces, params: fifth_check(faces, params),
        ("fifth", "check_advantage"): lambda faces, params: fifth_check(faces, params, advantage=True),
        ("fifth", "check_disadvantage"): lambda faces, params: fifth_check(faces, params, disadvantage=True),
        ("fifth", "attack"): lambda faces, params: fifth_attack(faces, params),
        ("fifth", "attack_advantage"): lambda faces, params: fifth_attack(faces, params, advantage=True),
        ("fifth", "attack_disadvantage"): lambda faces, params: fifth_attack(faces, params, disadvantage=True),
        ("fifth", "damage"): lambda faces, params: fifth.damage(
            _num(params, "dice", sum(int(face) for face in faces) if faces else 0),
            modifier=_num(params, "modifier"), critical=_flag(params, "critical")),
        ("fifth", "death"): lambda faces, params: fifth.death_save(_face(faces)),
        ("fifth", "concentration"): lambda faces, params: fifth.concentration(
            _face(faces), _num(params, "modifier"), _num(params, "damage")),
        ("fifth", "ability_mod"): lambda faces, params: _o(True, fifth.ability_mod(_num(params, "score", 10)), 0),
        ("fifth", "proficiency"): lambda faces, params: _o(True, fifth.proficiency_bonus(_num(params, "level", 1)), 0),
        ("fourth", "attack"): lambda faces, params: fourth.attack(
            _face(faces), _num(params, "bonus"), _num(params, "defence", 15), degrees=_flag(params, "degrees")),
        ("fourth", "skill"): lambda faces, params: fourth.skill(
            _face(faces), _num(params, "bonus"), _num(params, "dc", 15), degrees=_flag(params, "degrees")),
        ("fourth", "draw_steel"): lambda faces, params: fourth.draw_steel(sum(int(face) for face in faces) or _num(params, "total")),
        ("fourth", "trespasser"): lambda faces, params: fourth.trespasser(_num(params, "margin")),
        ("fourth", "spend_surge"): lambda faces, params: fourth.spend_surge(
            _num(params, "hp"), _num(params, "max_hp", 1), _num(params, "surges")),
        ("fourth", "bloodied"): lambda faces, params: _o(
            fourth.bloodied(_num(params, "hp"), _num(params, "max_hp", 1)), _num(params, "hp"), 0),
        ("fourth", "surge_heal"): lambda faces, params: _o(True, fourth.surge_heal(_num(params, "max_hp")), 0),
        ("fourth", "half_level"): lambda faces, params: _o(True, fourth.half_level(_num(params, "level", 1)), 0),
        ("fourth", "attack_bonus"): lambda faces, params: _o(
            True, fourth.attack_bonus(_num(params, "modifier"), _num(params, "level", 1)), 0),
        ("fourth", "skill_challenge"): lambda faces, params: fourth.skill_challenge(
            _num(params, "successes"), _num(params, "failures"), need=_num(params, "need"),
            fail_at=_num(params, "fail_at", 3) or 3),
        ("fourth", "turn"): lambda faces, params: _o(
            True, len(fourth.turn_budget(_text(params, "style", "4e")).get("actions") or []), 0,
            level=str(fourth.turn_budget(_text(params, "style", "4e")).get("style") or "4e")),
        ("osr", "attack"): lambda faces, params: osr.attack(_face(faces), _num(params, "bonus"), _num(params, "target", 10)),
        ("osr", "save"): lambda faces, params: osr.save(_face(faces), _num(params, "target", 15)),
        ("osr", "chance"): lambda faces, params: osr.chance(_face(faces, default=1), succeed_on=_num(params, "succeed_on", 1) or 1),
        ("osr", "thief"): lambda faces, params: osr.thief(_face(faces), _num(params, "percent")),
        ("osr", "reaction"): lambda faces, params: osr.reaction(sum(int(face) for face in faces) or _face(faces)),
        ("osr", "morale"): lambda faces, params: osr.morale(sum(int(face) for face in faces) or _face(faces), _num(params, "score", 7)),
        ("osr", "initiative"): lambda faces, params: osr.initiative(_face(faces), _face(faces, 1)),
        ("osr", "exploration"): lambda faces, params: osr.exploration_turn(_num(params, "turn")),
        ("osr", "torch"): lambda faces, params: osr.torch_clock(_num(params, "burned"), _num(params, "capacity", 6) or 6),
        ("osr", "wandering"): lambda faces, params: osr.wandering(_face(faces, default=1), _num(params, "turn")),
        ("tiny", "test"): lambda faces, params: tiny.test([int(face) for face in faces], focus=_flag(params, "focus")),
        ("tiny", "focus"): lambda faces, params: tiny.focus([int(face) for face in faces]),
        ("tiny", "advantage"): lambda faces, params: tiny.advantage([int(face) for face in faces], focus=_flag(params, "focus")),
        ("tiny", "disadvantage"): lambda faces, params: tiny.disadvantage([int(face) for face in faces], focus=_flag(params, "focus")),
        ("tiny", "evade"): lambda faces, params: tiny.evade([int(face) for face in faces], focus=_flag(params, "focus")),
        ("gumshoe", "clue"): lambda faces, params: gumshoe.clue(_num(params, "rating"), spend=_num(params, "spend")),
        ("gumshoe", "test"): lambda faces, params: gumshoe.test(
            _face(faces), _num(params, "spend"), _num(params, "difficulty", 4) or 4),
        ("gumshoe", "damage"): lambda faces, params: gumshoe.damage(_face(faces), _num(params, "modifier")),
        ("gumshoe", "health"): lambda faces, params: gumshoe.health_ladder(_num(params, "current")),
        ("gumshoe", "stability"): lambda faces, params: gumshoe.stability_ladder(_num(params, "current")),
        ("gumshoe", "contest"): lambda faces, params: gumshoe.contest(
            [(_face(faces), _num(params, "spend"))],
            [(_face(faces, 1), _num(params, "other_spend"))],
            _num(params, "difficulty", 4) or 4),
        ("gurps", "success"): lambda faces, params: gurps.success_roll([int(face) for face in faces], _num(params, "skill", 10)),
        ("gurps", "contest"): lambda faces, params: gurps.contest(
            [int(face) for face in faces[:3]], _num(params, "a_skill", 10),
            [int(face) for face in faces[3:6]], _num(params, "b_skill", 10)),
        ("gurps", "defense"): lambda faces, params: gurps.defense(
            [int(face) for face in faces], _num(params, "score", 10), kind=_text(params, "kind", "dodge")),
        ("gurps", "damage"): lambda faces, params: gurps.damage_after_dr(
            _num(params, "damage", _face(faces)), _num(params, "dr"), _text(params, "wound", "cr")),
        ("gurps", "hit_points"): lambda faces, params: _gurps_hp(params),
        ("gurps", "fatigue"): lambda faces, params: _o(
            True, gurps.spend_fp(_num(params, "fp"), _num(params, "cost")).get("fp", 0), 0),
        ("ore", "resolve"): lambda faces, params: ore.resolve([int(face) for face in faces], difficulty=_num(params, "difficulty")),
        ("ore", "strike"): lambda faces, params: ore.strike([int(face) for face in faces], difficulty=_num(params, "difficulty")),
        ("ore", "pool"): lambda faces, params: _o(
            True, ore.pool_size(_num(params, "stat"), _num(params, "skill"), penalty=_num(params, "penalty")), 0),
        ("ore", "location"): lambda faces, params: _o(
            True, _num(params, "height", _face(faces)), 0,
            level=ore.hit_location(_num(params, "height", _face(faces)))),
        ("ore", "shock"): lambda faces, params: _ore_wound(params, "shock"),
        ("ore", "killing"): lambda faces, params: _ore_wound(params, "killing"),
        ("fitd", "action"): lambda faces, params: fitd.action_roll(
            [int(face) for face in faces], rating=_num(params, "rating"), extra_dice=_num(params, "extra"),
            position=_text(params, "position", "risky"), effect=_text(params, "effect", "standard")),
        ("fitd", "resist"): lambda faces, params: fitd.resistance_roll(
            [int(face) for face in faces], rating=_num(params, "rating")),
        ("fitd", "fortune"): lambda faces, params: fitd.fortune_roll(
            [int(face) for face in faces], zero_dice=_flag(params, "zero")),
        ("fitd", "stress"): lambda faces, params: _fitd_stress(params, _num(params, "amount")),
        ("fitd", "push"): lambda faces, params: _fitd_stress(params, fitd.stress_cost("push")),
        ("fitd", "assist"): lambda faces, params: _fitd_stress(params, fitd.stress_cost("assist")),
        ("fitd", "harm"): lambda faces, params: _fitd_harm(params),
        ("fitd", "clock"): lambda faces, params: _o(
            True, fitd.clock_ticks(_text(params, "effect", "standard"), critical=_flag(params, "critical")), 0),
        ("fitd", "heat"): lambda faces, params: _o(
            True, fitd.heat_track(_num(params, "current"), _num(params, "amount", 1)).get("heat", 0),
            fitd.heat_track(_num(params, "current"), _num(params, "amount", 1)).get("wanted", 0)),
        ("fitd", "bargain"): lambda faces, params: _o(True, fitd.devils_bargain().get("extra_dice", 1), 0),
        ("fitd", "xp"): lambda faces, params: _o(
            True, fitd.xp_mark(position=_text(params, "position", "risky"), session_trigger=_flag(params, "trigger")), 0),
        ("fate", "roll"): lambda faces, params: fate.resolve(
            _fudge(faces), _num(params, "skill"), _num(params, "opposition"), invokes=_num(params, "invokes")),
        ("fate", "invoke"): lambda faces, params: fate.invoke(
            _fudge(faces), _num(params, "skill"), _num(params, "opposition"), mode="plus2"),
        ("fate", "reroll"): lambda faces, params: fate.invoke(
            _fudge(faces), _num(params, "skill"), _num(params, "opposition"), mode="reroll", new_dice=_fudge(faces)),
        ("fate", "stress"): lambda faces, params: _o(
            fate.absorb_stress(_num(params, "amount")).get("ok"),
            fate.absorb_stress(_num(params, "amount")).get("absorbed", 0),
            fate.absorb_stress(_num(params, "amount")).get("remaining", 0)),
        ("fate", "absorb"): lambda faces, params: _fate_absorb(params),
        ("fate", "consequence"): lambda faces, params: _o(
            True, fate.consequence(_text(params, "severity", "mild")).get("absorbs", 0), 0,
            level=_text(params, "severity", "mild")),
        ("fate", "concede"): lambda faces, params: fate.concede(before_roll=_flag(params, "before")),
        ("fate", "taken_out"): lambda faces, params: fate.taken_out(_num(params, "shifts")),
        ("amber", "compare"): lambda faces, params: amber.compare(
            _num(params, "left"), _num(params, "right"), attribute=_text(params, "attribute", "Warfare"),
            footing_changed=_flag(params, "footing")),
        ("amber", "footing"): lambda faces, params: amber.footing(
            _num(params, "left"), _num(params, "right"), attribute=_text(params, "attribute", "Warfare"),
            tactic=_text(params, "tactic", "attribute")),
        ("amber", "endurance"): lambda faces, params: amber.endurance_duration(_num(params, "left"), _num(params, "right")),
        ("amber", "stuff"): lambda faces, params: amber.stuff_note(_num(params, "stuff")),
        ("pool", "roll"): lambda faces, params: pool.roll(
            [int(face) for face in faces], sides=_num(params, "sides", 6) or 6,
            success_on=_num(params, "success_on", 6) or 6, need=_num(params, "need", 1) or 1,
            read=_text(params, "read", "count")),
        ("pool", "push"): lambda faces, params: _o(
            (_num(params, "kept") + sum(1 for face in faces if int(face) >= (_num(params, "success_on", 6) or 6)))
            >= (_num(params, "need", 1) or 1),
            _num(params, "kept") + sum(1 for face in faces if int(face) >= (_num(params, "success_on", 6) or 6)),
            0),
        ("quorum", "retrieve"): lambda faces, params: quorum.retrieve(
            _face(faces), _num(params, "opacity", 4) or 4, bonus=_num(params, "bonus")),
        ("icrpg", "attempt"): lambda faces, params: icrpg.attempt(
            _face(faces), _num(params, "stat"), _num(params, "target", 12),
            hard=_flag(params, "hard"), easy=_flag(params, "easy")),
        ("icrpg", "effort"): lambda faces, params: icrpg.effort(
            _face(faces), _num(params, "bonus"), ultimate=_flag(params, "ultimate"),
            ultimate_die=_face(faces, 1, 0) if _flag(params, "ultimate") else 0),
        ("icrpg", "wear"): lambda faces, params: icrpg.wear(_num(params, "hp"), _num(params, "amount")),
        ("icrpg", "dying"): lambda faces, params: icrpg.dying(_face(faces)),
        ("icrpg", "timer"): lambda faces, params: icrpg.timer(_face(faces)),
        ("icrpg", "tick"): lambda faces, params: icrpg.tick(_num(params, "remaining")),
        ("icrpg", "distance"): lambda faces, params: icrpg.distance(_text(params, "band", "near")),
        ("icrpg", "turn"): lambda faces, params: icrpg.turn_move(_text(params, "band", "near"), act=_flag(params, "act")),
    }


def _gurps_hp(params):
    from .engines import gurps
    info = gurps.hp_effects(_num(params, "hp"), _num(params, "max_hp", 10))
    if info.get("dead"):
        level = "dead"
    elif info.get("death_check"):
        level = "death"
    elif info.get("consciousness_check"):
        level = "down"
    elif info.get("half_move_dodge"):
        level = "hurt"
    else:
        level = "up"
    return _o(not info.get("dead"), info.get("hp", 0), 0, level=level)


def _fitd_harm(params):
    from .engines import fitd
    info = fitd.harm_level(_num(params, "level"))
    return _o(not info.get("fatal"), int(info.get("level") or _num(params, "level")), 0,
              level=str(info.get("text") or ""))


def _fitd_stress(params, amount):
    from .engines import fitd
    info = fitd.apply_stress(_num(params, "current"), amount)
    return _o(not info.get("taken_out"), info.get("stress", 0), info.get("trauma", 0))


def _ore_wound(params, kind):
    from .engines import ore
    name = _text(params, "location", "Torso")
    boxes = _num(params, "boxes") or int(ore.DEFAULT_BOXES.get(name, 5))
    state = {name: {
        "boxes": boxes, "shock": _num(params, "shock"), "killing": _num(params, "killing"),
    }}
    apply = ore.apply_shock if kind == "shock" else ore.apply_killing
    loc = apply(state, name, _num(params, "amount", 1) or 1)[name]
    return _o(loc["killing"] < loc["boxes"], loc["shock"], loc["killing"], level=name)


def _fate_absorb(params):
    from .engines import fate
    info = fate.absorb_hit(_num(params, "shifts"))
    return _o(bool(info.get("ok")), int(info.get("stress_box") or 0), int(info.get("remaining") or 0),
              level="taken_out" if info.get("taken_out") else "absorbed")


def _pushed(sides, success_on, need):
    proc = _proc(
        "push", "Push", "pool", "push", count={"ref": "input.dice"}, sides=sides,
        inputs=_n("dice", "kept"),
        params={"kept": "in", "success_on": success_on, "need": need},
    )
    proc["steps"].insert(0, {"op": "adjust", "track": "attribute_damage", "amount": {"lit": 1}})
    return proc


_CALLS = _calls()


# --- documents --------------------------------------------------------------


def _inputs(names, kinds=None):
    kinds = kinds or {}
    return [{"name": name, "type": kinds.get(name, "number")} for name in names]


def _value(spec):
    if spec == "in":
        raise ValueError("a passed value names its input")
    if isinstance(spec, tuple) and spec and spec[0] == "in":
        return {"ref": f"input.{spec[1]}"}
    if isinstance(spec, dict):
        return spec
    if isinstance(spec, bool):
        return {"lit": spec, "type": "boolean"}
    if isinstance(spec, str):
        return {"lit": spec, "type": "entity"}
    return {"lit": int(spec)}


def _proc(pid, label, family, call, *, count=1, sides=20, inputs=None, params=None,
          keep=None, cost=None):
    """One procedure: roll (or pass no dice), then publish success, total, and margin."""
    passed = {}
    for key, spec in (params or {}).items():
        if spec == "in":
            passed[key] = {"ref": f"input.{key}"}
        else:
            passed[key] = _value(spec)
    step = {
        "op": "roll", "as": "die",
        "count": count if isinstance(count, dict) else {"lit": int(count)},
        "sides": int(sides), "mode": "sum",
        "instrument": "family", "family": family, "call": call, "with": passed,
    }
    if keep:
        step["keep"] = keep
        step["keep_n"] = 1
    steps = [
        step,
        {"op": "set", "name": "success", "type": "boolean",
         "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}},
        {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}},
        {"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}},
    ]
    outputs = [
        {"name": "success", "type": "boolean"},
        {"name": "total", "type": "number"},
        {"name": "margin", "type": "number"},
    ]
    return construct(pid, label, steps, inputs=inputs or [], outputs=outputs, cost=cost)


def _n(*names):
    return _inputs(names)


def _e(*pairs):
    return _inputs([name for name, _kind in pairs], {name: kind for name, kind in pairs})


def dicebound_set(profile: dict) -> dict:
    """Dicebound: shown faces fill the pool; a d20 gate reads the situation; a boss keeps the high die."""
    rules = profile.get("rules") or {}
    reactions = max(1, int(rules.get("reactions_per_round") or 1))
    resources = [
        {"id": "brawn", "label": "Brawn", "min": 0, "max": 40, "initial": 0, "owner": "personal"},
        {"id": "finesse", "label": "Finesse", "min": 0, "max": 40, "initial": 0, "owner": "personal"},
        {"id": "vision", "label": "Vision", "min": 0, "max": 40, "initial": 0, "owner": "personal"},
        {"id": "insight", "label": "Insight", "min": 0, "max": 40, "initial": 0, "owner": "personal"},
        {"id": "sanity", "label": "Sanity", "min": 0, "max": 40, "initial": 10, "owner": "personal"},
        {"id": "reaction", "label": "Reactions", "min": 0, "max": reactions, "initial": reactions, "owner": "personal"},
    ]
    opening = construct(
        "open_pool", "Open the pool",
        [
            {"op": "adjust", "resource": "brawn", "set": {"ref": "input.brawn"}},
            {"op": "adjust", "resource": "finesse", "set": {"ref": "input.finesse"}},
            {"op": "adjust", "resource": "vision", "set": {"ref": "input.vision"}},
            {"op": "adjust", "resource": "insight", "set": {"ref": "input.insight"}},
            {"op": "adjust", "resource": "reaction", "set": {"lit": reactions}},
        ],
        inputs=_n("brawn", "finesse", "vision", "insight"),
    )
    # The place charges Sanity once on a real round. The campaign decides when this runs.
    toll = construct(
        "sanity_toll", "Place toll",
        [{"op": "adjust", "resource": "sanity", "amount": {"lit": -1}}],
    )
    gate_inputs = _e(
        ("dc", "number"), ("proficiency", "number"), ("partial", "number"),
        ("environment", "number"), ("resist", "number"), ("choice", "number"),
        ("per_point", "number"), ("spent", "number"), ("excess", "number"),
        ("omen", "number"), ("ability", "entity"), ("tag", "entity"),
    )
    gate_params = {
        "dc": "in", "proficiency": "in", "partial": "in", "environment": "in",
        "resist": "in", "choice": "in", "per_point": "in", "spent": "in",
        "excess": "in", "omen": "in", "ability": "in", "tag": "in",
    }
    gate = _proc("gate", "Situational check", "dicebound", "gate", sides=20,
                 inputs=gate_inputs, params=gate_params)
    check = _proc("check", "Ability check", "dicebound", "check", sides=20,
                  inputs=_n("modifier", "dc"), params={"modifier": "in", "dc": "in"})
    attack = _proc(
        "attack", "Attack", "dicebound", "attack", sides=20,
        inputs=_n("to_hit", "ac"), params={"to_hit": "in", "ac": "in"},
    )
    boss = _proc(
        "boss_attack", "Boss attack", "dicebound", "boss", count=2, sides=20,
        inputs=_n("to_hit", "ac"), params={"to_hit": "in", "ac": "in"},
    )
    # The blow uses the higher die. The attack table reads the sum of both faces.
    boss["steps"].append({
        "op": "set", "name": "table", "type": "number",
        "value": {"read": "die", "reading": "sum"},
    })
    boss["outputs"].append({"name": "table", "type": "number"})
    spends = _n("spend_brawn", "spend_finesse", "spend_vision", "spend_insight")
    counter = _proc(
        "counter", "Counter", "dicebound", "gate", sides=20,
        inputs=gate_inputs + spends, params=gate_params,
    )
    for index, attr in enumerate(("brawn", "finesse", "vision", "insight")):
        counter["steps"].insert(index, {
            "op": "adjust", "resource": attr,
            "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": f"input.spend_{attr}"}]},
        })
    counter["cost"] = [{"resource": "reaction", "amount": 1}]
    return document(
        [opening, check, gate, attack, boss, toll, counter],
        revision="dicebound-full-1",
        resources=resources,
    )


def ember_set(_profile: dict) -> dict:
    return document([
        _proc("check", "Ability check", "ember", "check", sides=20,
              inputs=_n("modifier", "dc"), params={"modifier": "in", "dc": "in"}),
        _proc("attack", "Attack", "ember", "attack", sides=20,
              inputs=_n("to_hit", "ac"), params={"to_hit": "in", "ac": "in"}),
    ], revision="ember-full-1", resources=[
        {"id": "hp", "label": "Hit points", "min": 0, "max": 999, "initial": 10, "owner": "personal"},
    ])


def _brp_rules(profile):
    rules = profile.get("rules") or {}
    return {
        "critical_roll": int(rules.get("critical_roll", 1) or 1),
        "fumble_roll": int(rules.get("fumble_roll", 100) or 100),
        "fumble_from": int(rules.get("fumble_from", 96) or 96),
        "fumble_below": int(rules.get("fumble_below", 50) or 50),
        "hard_div": int(rules.get("hard_divisor", 2) or 2),
        "extreme_div": int(rules.get("extreme_divisor", 5) or 5),
    }


def brp_set(profile: dict) -> dict:
    tuned = _brp_rules(profile)
    check = _proc(
        "check", "Percentile check", "brp", "check", sides=100,
        inputs=_e(("value", "number"), ("difficulty", "entity")),
        params={"value": "in", "difficulty": "in", **tuned},
    )
    return document([
        check,
        _proc("bonus_die", "Bonus die", "brp", "bonus", count=0,
              inputs=_n("tens", "extra"), params={"tens": "in", "extra": "in"}),
        _proc("penalty_die", "Penalty die", "brp", "penalty", count=0,
              inputs=_n("tens", "extra"), params={"tens": "in", "extra": "in"}),
        _proc("opposed", "Opposed roll", "brp", "opposed", count=0, inputs=_e(
            ("a_level", "entity"), ("a_value", "number"), ("a_roll", "number"),
            ("b_level", "entity"), ("b_value", "number"), ("b_roll", "number"),
        ), params={key: "in" for key in ("a_level", "a_value", "a_roll", "b_level", "b_value", "b_roll")}),
        _proc("defence", "Dodge or fight back", "brp", "defence", count=0, inputs=_e(
            ("a_level", "entity"), ("a_value", "number"), ("a_roll", "number"),
            ("b_level", "entity"), ("b_value", "number"), ("b_roll", "number"),
            ("mode", "entity"),
        ), params={key: "in" for key in ("a_level", "a_value", "a_roll", "b_level", "b_value", "b_roll", "mode")}),
        _proc("damage_bonus", "Damage bonus", "brp", "damage_bonus", count=0,
              inputs=_n("strength", "size"), params={"strength": "in", "size": "in"}),
        _proc("temporary_insanity", "Temporary insanity", "brp", "temporary_insanity", count=0,
              inputs=_n("loss"), params={"loss": "in"}),
        _proc("indefinite_insanity", "Indefinite insanity", "brp", "indefinite_insanity", count=0,
              inputs=_n("day_loss", "current"), params={"day_loss": "in", "current": "in"}),
        _proc("skill_tick", "Skill improvement check", "brp", "skill_tick", sides=100,
              inputs=_n("skill"), params={"skill": "in"}),
        _proc("skill_gain", "Skill improvement gain", "brp", "skill_gain", sides=10),
    ], revision="brp-full-1", resources=[
        {"id": "sanity", "label": "Sanity", "min": 0, "max": 99, "initial": 50, "owner": "personal"},
        {"id": "luck", "label": "Luck", "min": 0, "max": 99, "initial": 50, "owner": "personal"},
    ], tracks=[{"id": "hp", "label": "Hit points", "min": 0, "max": 20, "initial": 10}])


def d20_set(_profile: dict) -> dict:
    mod = _n("modifier", "dc")
    both = {"modifier": "in", "dc": "in"}
    return document([
        _proc("check", "Check", "d20", "check", inputs=mod, params=both),
        _proc("save", "Saving throw", "d20", "save", inputs=mod, params=both),
        _proc("attack", "Attack", "d20", "attack", inputs=_n("modifier", "ac", "confirm", "threat"),
              params={"modifier": "in", "ac": "in", "confirm": "in", "threat": "in"}),
        _proc("confirm", "Confirm a critical", "d20", "confirm", inputs=_n("modifier", "ac"),
              params={"modifier": "in", "ac": "in"}),
        _proc("take10", "Take 10", "d20", "take10", count=0, inputs=mod, params=both),
        _proc("take20", "Take 20", "d20", "take20", count=0, inputs=mod, params=both),
        _proc("damage", "Damage", "d20", "damage", count=0, inputs=_n("dice", "modifier", "multiply"),
              params={"dice": "in", "modifier": "in", "multiply": "in"}),
        _proc("initiative", "Initiative", "d20", "initiative", inputs=_n("modifier"), params={"modifier": "in"}),
        _proc("opportunity", "Attack of opportunity", "d20", "opportunity", count=0, inputs=_e(
            ("leaving", "boolean"), ("casting", "boolean")), params={"leaving": "in", "casting": "in"}),
        _proc("hit_points", "Hit points", "d20", "hit_points", count=0, inputs=_n("current"), params={"current": "in"}),
        _proc("ability_mod", "Ability modifier", "d20", "ability_mod", count=0, inputs=_n("score"), params={"score": "in"}),
    ], revision="d20-full-1")


def fifth_set(_profile: dict) -> dict:
    mod = _n("modifier", "dc")
    both = {"modifier": "in", "dc": "in"}
    attack_in = _n("modifier", "ac")
    attack_params = {"modifier": "in", "ac": "in"}
    return document([
        _proc("check", "Check", "fifth", "check", inputs=mod, params=both),
        _proc("check_advantage", "Check with advantage", "fifth", "check_advantage", count=2, inputs=mod, params=both),
        _proc("check_disadvantage", "Check with disadvantage", "fifth", "check_disadvantage", count=2, inputs=mod, params=both),
        _proc("attack", "Attack", "fifth", "attack", inputs=attack_in, params=attack_params),
        _proc("attack_advantage", "Attack with advantage", "fifth", "attack_advantage", count=2,
              inputs=attack_in, params=attack_params),
        _proc("attack_disadvantage", "Attack with disadvantage", "fifth", "attack_disadvantage", count=2,
              inputs=attack_in, params=attack_params),
        _proc("damage", "Damage", "fifth", "damage", count=0,
              inputs=_e(("dice", "number"), ("modifier", "number"), ("critical", "boolean")),
              params={"dice": "in", "modifier": "in", "critical": "in"}),
        _proc("death_save", "Death saving throw", "fifth", "death"),
        _proc("concentration", "Concentration", "fifth", "concentration",
              inputs=_n("modifier", "damage"), params={"modifier": "in", "damage": "in"}),
        _proc("ability_mod", "Ability modifier", "fifth", "ability_mod", count=0, inputs=_n("score"), params={"score": "in"}),
        _proc("proficiency", "Proficiency bonus", "fifth", "proficiency", count=0, inputs=_n("level"), params={"level": "in"}),
    ], revision="fifth-full-1")


def fourth_set(_profile: dict) -> dict:
    return document([
        _proc("attack", "Attack", "fourth", "attack", inputs=_e(
            ("bonus", "number"), ("defence", "number"), ("degrees", "boolean")),
              params={"bonus": "in", "defence": "in", "degrees": "in"}),
        _proc("skill", "Skill check", "fourth", "skill", inputs=_e(
            ("bonus", "number"), ("dc", "number"), ("degrees", "boolean")),
              params={"bonus": "in", "dc": "in", "degrees": "in"}),
        _proc("draw_steel", "Draw Steel tier", "fourth", "draw_steel", count=2, sides=10),
        _proc("trespasser", "Trespasser sparks", "fourth", "trespasser", count=0, inputs=_n("margin"), params={"margin": "in"}),
        _proc("spend_surge", "Spend a surge", "fourth", "spend_surge", count=0,
              inputs=_n("hp", "max_hp", "surges"), params={"hp": "in", "max_hp": "in", "surges": "in"}),
        _proc("bloodied", "Bloodied", "fourth", "bloodied", count=0, inputs=_n("hp", "max_hp"), params={"hp": "in", "max_hp": "in"}),
        _proc("surge_heal", "Surge value", "fourth", "surge_heal", count=0, inputs=_n("max_hp"), params={"max_hp": "in"}),
        _proc("half_level", "Half level", "fourth", "half_level", count=0, inputs=_n("level"), params={"level": "in"}),
        _proc("attack_bonus", "Attack bonus", "fourth", "attack_bonus", count=0,
              inputs=_n("modifier", "level"), params={"modifier": "in", "level": "in"}),
        _proc("skill_challenge", "Skill challenge", "fourth", "skill_challenge", count=0,
              inputs=_n("successes", "failures", "need", "fail_at"),
              params={"successes": "in", "failures": "in", "need": "in", "fail_at": "in"}),
        _proc("turn", "Turn", "fourth", "turn", count=0, inputs=_e(("style", "entity")), params={"style": "in"}),
    ], revision="fourth-full-1", resources=[
        {"id": "surge", "label": "Surges", "min": 0, "max": 12, "initial": 2, "owner": "personal"},
    ])


def osr_set(_profile: dict) -> dict:
    return document([
        _proc("attack", "Attack", "osr", "attack", inputs=_n("bonus", "target"), params={"bonus": "in", "target": "in"}),
        _proc("save", "Saving throw", "osr", "save", inputs=_n("target"), params={"target": "in"}),
        _proc("chance", "Dungeon chance", "osr", "chance", sides=6, inputs=_n("succeed_on"), params={"succeed_on": "in"}),
        _proc("thief", "Thief skill", "osr", "thief", sides=100, inputs=_n("percent"), params={"percent": "in"}),
        _proc("reaction", "Reaction", "osr", "reaction", count=2, sides=6),
        _proc("morale", "Morale", "osr", "morale", count=2, sides=6, inputs=_n("score"), params={"score": "in"}),
        _proc("initiative", "Initiative", "osr", "initiative", count=2, sides=6),
        _proc("exploration", "Exploration turn", "osr", "exploration", count=0, inputs=_n("turn"), params={"turn": "in"}),
        _proc("torch", "Torch clock", "osr", "torch", count=0, inputs=_n("burned", "capacity"), params={"burned": "in", "capacity": "in"}),
        _proc("wandering", "Wandering monsters", "osr", "wandering", sides=6, inputs=_n("turn"), params={"turn": "in"}),
    ], revision="osr-full-1")


def tiny_set(_profile: dict) -> dict:
    focus = _e(("focus", "boolean"))
    return document([
        _proc("test", "Test", "tiny", "test", count=2, sides=6, inputs=focus, params={"focus": "in"}),
        _proc("focus", "Focused test", "tiny", "focus", count=2, sides=6),
        _proc("advantage", "Advantage", "tiny", "advantage", count=3, sides=6, inputs=focus, params={"focus": "in"}),
        _proc("disadvantage", "Disadvantage", "tiny", "disadvantage", sides=6, inputs=focus, params={"focus": "in"}),
        _proc("evade", "Evade", "tiny", "evade", count=2, sides=6, inputs=focus, params={"focus": "in"}),
    ], revision="tiny-full-1")


def gumshoe_set(_profile: dict) -> dict:
    return document([
        _proc("clue", "Investigative clue", "gumshoe", "clue", count=0,
              inputs=_n("rating", "spend"), params={"rating": "in", "spend": "in"}),
        _proc("test", "General test", "gumshoe", "test", sides=6,
              inputs=_n("spend", "difficulty"), params={"spend": "in", "difficulty": "in"}),
        _proc("contest", "Contest", "gumshoe", "contest", count=2, sides=6,
              inputs=_n("spend", "other_spend", "difficulty"),
              params={"spend": "in", "other_spend": "in", "difficulty": "in"}),
        _proc("damage", "Damage", "gumshoe", "damage", sides=6, inputs=_n("modifier"), params={"modifier": "in"}),
        _proc("health", "Health", "gumshoe", "health", count=0, inputs=_n("current"), params={"current": "in"}),
        _proc("stability", "Stability", "gumshoe", "stability", count=0, inputs=_n("current"), params={"current": "in"}),
    ], revision="gumshoe-full-1", resources=[
        {"id": "stability", "label": "Stability", "min": -12, "max": 12, "initial": 4, "owner": "personal"},
        {"id": "health", "label": "Health", "min": -12, "max": 12, "initial": 4, "owner": "personal"},
    ])


def gurps_set(_profile: dict) -> dict:
    return document([
        _proc("success", "Success roll", "gurps", "success", count=3, sides=6, inputs=_n("skill"), params={"skill": "in"}),
        _proc("contest", "Quick contest", "gurps", "contest", count=6, sides=6,
              inputs=_n("a_skill", "b_skill"), params={"a_skill": "in", "b_skill": "in"}),
        _proc("defense", "Active defense", "gurps", "defense", count=3, sides=6,
              inputs=_e(("score", "number"), ("kind", "entity")), params={"score": "in", "kind": "in"}),
        _proc("damage", "Damage after DR", "gurps", "damage", count=0,
              inputs=_e(("damage", "number"), ("dr", "number"), ("wound", "entity")),
              params={"damage": "in", "dr": "in", "wound": "in"}),
        _proc("hit_points", "Hit points", "gurps", "hit_points", count=0,
              inputs=_n("hp", "max_hp"), params={"hp": "in", "max_hp": "in"}),
        _proc("fatigue", "Fatigue", "gurps", "fatigue", count=0, inputs=_n("fp", "cost"), params={"fp": "in", "cost": "in"}),
    ], revision="gurps-full-1")


def ore_set(_profile: dict) -> dict:
    return document([
        _proc("resolve", "Read sets", "ore", "resolve", count={"ref": "input.dice"}, sides=10,
              inputs=_n("dice", "difficulty"), params={"difficulty": "in"}),
        _proc("strike", "Strike", "ore", "strike", count={"ref": "input.dice"}, sides=10,
              inputs=_n("dice", "difficulty"), params={"difficulty": "in"}),
        _proc("pool", "Pool size", "ore", "pool", count=0,
              inputs=_n("stat", "skill", "penalty"), params={"stat": "in", "skill": "in", "penalty": "in"}),
        _proc("location", "Hit location", "ore", "location", count=0, inputs=_n("height"), params={"height": "in"}),
        _proc("shock", "Shock", "ore", "shock", count=0, inputs=_e(
            ("location", "entity"), ("boxes", "number"), ("shock", "number"),
            ("killing", "number"), ("amount", "number")),
              params={"location": "in", "boxes": "in", "shock": "in", "killing": "in", "amount": "in"}),
        _proc("killing", "Killing", "ore", "killing", count=0, inputs=_e(
            ("location", "entity"), ("boxes", "number"), ("shock", "number"),
            ("killing", "number"), ("amount", "number")),
              params={"location": "in", "boxes": "in", "shock": "in", "killing": "in", "amount": "in"}),
    ], revision="ore-full-1")


def fitd_set(_profile: dict) -> dict:
    dice = {"ref": "input.dice"}
    action_in = _e(("dice", "number"), ("rating", "number"), ("extra", "number"),
                   ("position", "entity"), ("effect", "entity"))
    return document([
        _proc("action", "Action roll", "fitd", "action", count=dice, sides=6, inputs=action_in,
              params={"rating": "in", "extra": "in", "position": "in", "effect": "in"}),
        _proc("resist", "Resistance roll", "fitd", "resist", count=dice, sides=6,
              inputs=_n("dice", "rating"), params={"rating": "in"}),
        _proc("fortune", "Fortune roll", "fitd", "fortune", count=dice, sides=6,
              inputs=_e(("dice", "number"), ("zero", "boolean")), params={"zero": "in"}),
        _proc("stress", "Stress", "fitd", "stress", count=0, inputs=_n("current", "amount"),
              params={"current": "in", "amount": "in"}),
        _proc("push", "Push yourself", "fitd", "push", count=0, inputs=_n("current"), params={"current": "in"}),
        _proc("assist", "Assist", "fitd", "assist", count=0, inputs=_n("current"), params={"current": "in"}),
        _proc("harm", "Harm", "fitd", "harm", count=0, inputs=_n("level"), params={"level": "in"}),
        _proc("clock", "Clock ticks", "fitd", "clock", count=0,
              inputs=_e(("effect", "entity"), ("critical", "boolean")), params={"effect": "in", "critical": "in"}),
        _proc("heat", "Heat", "fitd", "heat", count=0, inputs=_n("current", "amount"),
              params={"current": "in", "amount": "in"}),
        _proc("bargain", "Devil's bargain", "fitd", "bargain", count=0),
        _proc("xp", "Experience mark", "fitd", "xp", count=0,
              inputs=_e(("position", "entity"), ("trigger", "boolean")), params={"position": "in", "trigger": "in"}),
    ], revision="fitd-full-1", resources=[
        {"id": "stress", "label": "Stress", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
    ])


def fate_set(profile: dict) -> dict:
    token = "Tokens" if profile.get("id") == "contextbound" else "Fate points"
    roll_in = _n("skill", "opposition")
    roll_params = {"skill": "in", "opposition": "in"}
    return document([
        _proc("roll", "4dF", "fate", "roll", count=4, sides=3, inputs=roll_in, params=roll_params),
        _proc("invoke", "Invoke for +2", "fate", "invoke", count=4, sides=3, inputs=roll_in, params=roll_params,
              cost=[{"resource": "fate", "amount": 1}]),
        _proc("reroll", "Invoke to reroll", "fate", "reroll", count=4, sides=3, inputs=roll_in, params=roll_params,
              cost=[{"resource": "fate", "amount": 1}]),
        _proc("stress", "Absorb stress", "fate", "stress", count=0, inputs=_n("amount"), params={"amount": "in"}),
        _proc("absorb", "Absorb a hit", "fate", "absorb", count=0, inputs=_n("shifts"), params={"shifts": "in"}),
        _proc("consequence", "Consequence", "fate", "consequence", count=0,
              inputs=_e(("severity", "entity")), params={"severity": "in"}),
        _proc("concede", "Concede", "fate", "concede", count=0,
              inputs=_e(("before", "boolean")), params={"before": "in"}),
        _proc("taken_out", "Taken out", "fate", "taken_out", count=0, inputs=_n("shifts"), params={"shifts": "in"}),
    ], revision="fate-full-1", resources=[
        {"id": "fate", "label": token, "min": 0, "max": 10, "initial": 3, "owner": "personal"},
    ])


def amber_set(_profile: dict) -> dict:
    ranks = _e(("left", "number"), ("right", "number"), ("attribute", "entity"))
    return document([
        _proc("compare", "Rank contest", "amber", "compare", count=0, inputs=_e(
            ("left", "number"), ("right", "number"), ("attribute", "entity"), ("footing", "boolean")),
              params={"left": "in", "right": "in", "attribute": "in", "footing": "in"}),
        _proc("footing", "Change the footing", "amber", "footing", count=0,
              inputs=_e(("left", "number"), ("right", "number"), ("attribute", "entity"), ("tactic", "entity")),
              params={"left": "in", "right": "in", "attribute": "in", "tactic": "in"}),
        _proc("endurance", "Endurance", "amber", "endurance", count=0, inputs=_n("left", "right"),
              params={"left": "in", "right": "in"}),
        _proc("stuff", "Stuff", "amber", "stuff", count=0, inputs=_n("stuff"), params={"stuff": "in"}),
    ], revision="amber-full-1")


def pool_set(profile: dict) -> dict:
    rules = profile.get("rules") or {}
    sides = int(rules.get("die_sides") or 6)
    success_on = int(rules.get("success_on") or 6)
    need = int(rules.get("need") or 1)
    read = str(rules.get("read") or "count")
    return document([
        _proc("test", "Skill test", "pool", "roll", count={"ref": "input.pool"}, sides=sides,
              inputs=_n("pool"),
              params={"sides": sides, "success_on": success_on, "need": need, "read": read}),
        _pushed(sides, success_on, need),
    ], revision="pool-full-1", tracks=[
        {"id": "attribute_damage", "label": "Attribute damage", "min": 0, "max": 5, "initial": 0},
    ])


def quorum_set(profile: dict) -> dict:
    from .engines.quorum import default_protocol
    kernels = profile.get("kernels") if isinstance(profile.get("kernels"), dict) else {}
    protocol = kernels.get("protocol") if isinstance(kernels.get("protocol"), dict) else default_protocol()
    moves = protocol.get("moves") or default_protocol()["moves"]
    lose = protocol.get("lose") or {}
    drift_at = int(lose.get("drift_gte") or 3)
    ticks_at = int(lose.get("ticks_lte") or 0)
    win = protocol.get("win") or {}
    procedures = []
    for move in moves:
        if not isinstance(move, dict):
            continue
        name = str(move.get("id") or "")
        cost = int((move.get("cost") or {}).get("Attention") or 0)
        discounts = move.get("discounts") if isinstance(move.get("discounts"), dict) else {}
        pay = [{"resource": "attention", "amount": cost}] if cost else None
        if name == "retrieve":
            procedures.append(_proc(
                "retrieve", "Retrieve", "quorum", "retrieve", sides=6,
                inputs=_e(("opacity", "number"), ("bonus", "number")),
                params={"opacity": "in", "bonus": "in"}, cost=pay,
            ))
            from .engines.quorum import retrieve_bonus
            scout = retrieve_bonus("scout")
            if scout:
                scout_cost = max(0, cost - int(discounts.get("scout") or 0))
                procedures.append(_proc(
                    "retrieve_scout", "Retrieve (scout)", "quorum", "retrieve", sides=6,
                    inputs=_e(("opacity", "number"), ("bonus", "number")),
                    params={
                        "opacity": "in",
                        "bonus": {"calc": "add", "of": [{"ref": "input.bonus"}, {"lit": scout}]},
                    },
                    cost=[{"resource": "attention", "amount": scout_cost}] if scout_cost else None,
                ))
        else:
            procedures.append(construct(
                name, name[:1].upper() + name[1:],
                [{"op": "set", "name": "paid", "type": "number", "value": {"lit": cost}}],
                outputs=[{"name": "paid", "type": "number"}],
                cost=pay,
            ))
        for role, discount in discounts.items():
            if name == "retrieve" and role == "scout":
                continue
            paid = max(0, cost - int(discount or 0))
            procedures.append(construct(
                f"{name}_{role}", f"{name[:1].upper() + name[1:]} ({role})",
                [{"op": "set", "name": "paid", "type": "number", "value": {"lit": paid}}],
                outputs=[{"name": "paid", "type": "number"}],
                cost=[{"resource": "attention", "amount": paid}] if paid else None,
            ))
    procedures.append(construct(
        "cell_failed", "Cell failure",
        [
            {"op": "set", "name": "lost", "type": "boolean", "value": {"any": [
                {"calc": "gte", "of": [{"ref": "input.drift"}, {"lit": drift_at}]},
                {"calc": "lte", "of": [{"ref": "input.ticks"}, {"lit": ticks_at}]},
            ]}},
        ],
        inputs=_n("drift", "ticks"),
        outputs=[{"name": "lost", "type": "boolean"}],
    ))
    seals = win.get("min_seals", "all")
    everyone = seals == "all"
    procedures.append(construct(
        "seal_rule", "What a lock needs",
        [
            {"op": "set", "name": "seals", "type": "number",
             "value": {"lit": 0 if everyone else int(seals or 0)}},
            {"op": "set", "name": "everyone", "type": "boolean",
             "value": {"lit": everyone, "type": "boolean"}},
        ],
        outputs=[{"name": "seals", "type": "number"}, {"name": "everyone", "type": "boolean"}],
    ))
    return document(
        procedures, revision=f"quorum-{profile.get('id') or 'quorum'}",
        resources=[{"id": "attention", "label": "Attention", "min": 0, "max": 12, "initial": 3, "owner": "personal"}],
        tracks=[
            {"id": "drift", "label": "Drift", "min": 0, "max": 12, "initial": 0},
            {"id": "ticks", "label": "Ticks", "min": 0, "max": 12, "initial": 6},
        ],
    )


def icrpg_set(_profile: dict) -> dict:
    return document([
        _proc("attempt", "Attempt", "icrpg", "attempt",
              inputs=_e(("stat", "number"), ("target", "number"), ("hard", "boolean"), ("easy", "boolean")),
              params={"stat": "in", "target": "in", "hard": "in", "easy": "in"}),
        _proc("effort", "Effort", "icrpg", "effort", count=2, sides=12,
              inputs=_e(("bonus", "number"), ("ultimate", "boolean")),
              params={"bonus": "in", "ultimate": "in"}),
        _proc("wear", "Wear hearts", "icrpg", "wear", count=0, inputs=_n("hp", "amount"),
              params={"hp": "in", "amount": "in"}),
        _proc("dying", "Dying", "icrpg", "dying", sides=6),
        _proc("timer", "Timer", "icrpg", "timer", sides=4),
        _proc("tick", "Tick", "icrpg", "tick", count=0, inputs=_n("remaining"), params={"remaining": "in"}),
        _proc("distance", "Distance", "icrpg", "distance", count=0, inputs=_e(("band", "entity")), params={"band": "in"}),
        _proc("turn", "Turn move", "icrpg", "turn", count=0,
              inputs=_e(("band", "entity"), ("act", "boolean")), params={"band": "in", "act": "in"}),
    ], revision="icrpg-full-1")


def _pay(cost) -> list | None:
    rows = []
    if isinstance(cost, dict):
        for resource, amount in cost.items():
            if int(amount or 0) > 0:
                rows.append({"resource": str(resource), "amount": int(amount)})
    return rows or None


def _effect_steps(effect: dict, *, other: bool = False) -> list:
    if not isinstance(effect, dict):
        return []
    kind = effect.get("kind")
    amount = int(effect.get("amount") or 0)
    if kind == "adjust" and effect.get("resource"):
        step = {"op": "adjust", "resource": str(effect["resource"]), "amount": {"lit": amount}}
        if other:
            step["target"] = "other"
        return [step]
    if kind == "adjust_track" and effect.get("track"):
        step = {"op": "advance", "track": str(effect["track"]), "amount": {"lit": amount}}
        if other:
            step["target"] = "other"
        return [step]
    return []


def _player(proc: dict, *, other: bool = False) -> dict:
    proc["player_action"] = True
    if other:
        proc["target"] = "other_actor"
    return proc


def _kernel_actions(spec: dict) -> list:
    procedures = []
    struggle = spec.get("card_struggle") if isinstance(spec.get("card_struggle"), dict) else {}
    hand = "hand"
    spent = "spent"
    for action in spec.get("actions") or []:
        if not isinstance(action, dict) or not action.get("id"):
            continue
        other = action.get("target") == "actor"
        roll = action.get("roll") if isinstance(action.get("roll"), dict) else None
        steps = []
        outputs = []
        if roll and "outcomes" in roll:
            steps.append({
                "op": "roll", "as": "die", "count": {"lit": 1},
                "sides": int(roll.get("sides") or 6), "mode": "sum",
            })
            for row in roll["outcomes"]:
                if not isinstance(row, dict):
                    continue
                steps.append({
                    "op": "branch",
                    "when": {"all": [
                        {"calc": "gte", "of": [{"read": "die", "reading": "sum"}, {"lit": int(row.get("min") or 1)}]},
                        {"calc": "lte", "of": [{"read": "die", "reading": "sum"}, {"lit": int(row.get("max") or 1)}]},
                    ]},
                    "then": _effect_steps(row.get("effect") or {}, other=other),
                })
        elif roll:
            threshold = int(roll.get("threshold") or 1)
            steps.append({
                "op": "roll", "as": "die", "count": {"lit": 1},
                "sides": int(roll.get("sides") or 20), "mode": "sum",
                "against": {"lit": threshold},
            })
            steps.append({
                "op": "set", "name": "success", "type": "boolean",
                "value": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]},
            })
            outputs.append({"name": "success", "type": "boolean"})
            hit = _effect_steps(action.get("hit") or {}, other=other)
            miss = _effect_steps(action.get("miss") or {}, other=other)
            if hit or miss:
                steps.append({"op": "branch", "when": {"ref": "success"}, "then": hit, "else": miss})
        else:
            steps.extend(_effect_steps(action.get("hit") or {}, other=other) or [
                {"op": "set", "name": "done", "type": "number", "value": {"lit": 1}},
            ])
        procedures.append(_player(construct(
            str(action["id"]), str(action.get("label") or action["id"]), steps,
            outputs=outputs, cost=_pay(action.get("cost")),
        ), other=other))
    cards = {row["id"]: row for row in struggle.get("cards") or [] if isinstance(row, dict) and row.get("id")}
    for card in cards.values():
        for play in card.get("plays") or []:
            if not isinstance(play, dict) or not play.get("id"):
                continue
            icon = str(play.get("icon") or "")
            card_id = str(card["id"])
            steps = [
                {"op": "move", "card": card_id, "from": hand, "to": spent},
                {"op": "compare", "as": "margin",
                 "left": {"ref": f"card.{card_id}", "reading": "icons", "at": {"lit": icon}},
                 "right": {"ref": f"aim.zone.{hand}", "reading": "icons", "at": {"lit": icon}}},
                {"op": "set", "name": "win", "type": "boolean",
                 "value": {"calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}]}},
                {"op": "set", "name": "tie", "type": "boolean",
                 "value": {"calc": "eq", "of": [{"ref": "margin"}, {"lit": 0}]}},
                {"op": "set", "name": "loss", "type": "boolean",
                 "value": {"calc": "lt", "of": [{"ref": "margin"}, {"lit": 0}]}},
                {"op": "branch", "when": {"ref": "win"}, "then": _effect_steps(play.get("win") or {}, other=True)},
                {"op": "branch", "when": {"ref": "tie"}, "then": _effect_steps(play.get("tie") or {}, other=True)},
                {"op": "branch", "when": {"ref": "loss"}, "then": _effect_steps(play.get("loss") or {}, other=True)},
            ]
            available = {"calc": "gte", "of": [
                {"ref": f"card.{card_id}", "reading": "icons", "at": {"lit": icon}},
                {"lit": int(play.get("icon_cost") or 1)},
            ]}
            procedures.append(_player(construct(
                str(play["id"]), str(play.get("label") or play["id"]), steps,
                outputs=[
                    {"name": "margin", "type": "number"},
                    {"name": "win", "type": "boolean"},
                    {"name": "tie", "type": "boolean"},
                    {"name": "loss", "type": "boolean"},
                ],
                cost=_pay(play.get("cost")),
                available=available,
            ), other=True))
    return procedures


def kernel_set(profile: dict) -> dict:
    spec = profile.get("kernels") or {}
    resources = []
    for row in spec.get("resources") or []:
        if isinstance(row, dict) and row.get("id"):
            resources.append({
                "id": str(row["id"]), "label": str(row.get("label") or row["id"]),
                "min": 0, "max": int(row.get("maximum") or 1),
                "initial": int(row.get("initial") or 0), "owner": "personal",
                "other_write": True,
            })
    tracks = []
    for row in spec.get("tracks") or []:
        if isinstance(row, dict) and row.get("id"):
            tracks.append({
                "id": str(row["id"]), "label": str(row.get("label") or row["id"]),
                "min": 0, "max": int(row.get("maximum") or 1), "initial": int(row.get("initial") or 0),
                "owner": "personal", "other_write": True,
            })
    struggle = spec.get("card_struggle") if isinstance(spec.get("card_struggle"), dict) else {}
    zones = None
    cards = None
    if struggle:
        icons = [str(icon) for icon in struggle.get("icons") or [] if icon]
        zones = [
            {"id": "hand", "initial": list(struggle.get("hand") or []),
             "owner": "personal", "visibility": "owner", "opposed_icons": icons},
            {"id": "spent", "initial": [], "owner": "personal", "visibility": "owner"},
        ]
        cards = []
        for row in struggle.get("cards") or []:
            if isinstance(row, dict) and row.get("id"):
                cards.append({
                    "id": str(row["id"]), "label": str(row.get("label") or row["id"]),
                    "icons": dict(row.get("icons") or {}),
                })
    procedures = _kernel_actions(spec)
    if not procedures:
        return {}
    return document(
        procedures, revision=f"kernel-{profile.get('id') or 'rules'}",
        resources=resources or None, tracks=tracks or None, zones=zones, cards=cards,
    )


def fill_kernel_starts(document: dict, spec: dict, entities) -> dict:
    """Write each actor's starting pile from the versioned kernels format."""
    struggle = spec.get("card_struggle") if isinstance(spec, dict) else None
    if not isinstance(document, dict) or not isinstance(struggle, dict):
        return document
    held = list(struggle.get("hand") or [])
    opposed = list(struggle.get("opposition_hand") or held)
    starts = {}
    for actor in entities or []:
        kind = getattr(actor, "kind", None)
        ident = getattr(actor, "id", None)
        if kind not in ("pc", "npc", "enemy") or not ident:
            continue
        starts[str(ident)] = list(opposed if kind != "pc" else held)
    if not starts:
        return document
    for zone in document.get("zones") or []:
        if (isinstance(zone, dict) and zone.get("owner") == "personal"
                and zone.get("opposed_icons") and "starts" not in zone):
            zone["starts"] = {key: list(cards) for key, cards in starts.items()}
    return document


_BUILDERS = {
    "dicebound": dicebound_set,
    "ember": ember_set,
    "brp": brp_set,
    "d20": d20_set,
    "fifth": fifth_set,
    "fourth": fourth_set,
    "osr": osr_set,
    "tiny": tiny_set,
    "gumshoe": gumshoe_set,
    "gurps": gurps_set,
    "ore": ore_set,
    "fitd": fitd_set,
    "fate": fate_set,
    "amber": amber_set,
    "pool": pool_set,
    "quorum": quorum_set,
    "icrpg": icrpg_set,
}


# --- groups: how the Engine page files a procedure ---------------------------
#
# A procedure may carry its own `group` and `when`. Generated sets get them here
# from what the procedure does, so every ruleset reads as grouped, described rules.

_GROUPS = (
    ("Advancement", ("xp", "improve", "skill_gain", "skill_tick", "proficiency", "half_level",
                     "ability_mod", "stuff")),
    ("Combat", ("attack", "strike", "blow", "boss", "counter", "defence", "defense", "evade",
                "opportunity", "damage", "shock", "killing", "soak", "absorb", "location")),
    ("Harm and recovery", ("harm", "health", "hit_points", "wear", "dying", "death", "bloodied",
                           "surge", "fatigue", "stability", "stress", "consequence", "concede",
                           "taken_out", "endurance", "cure", "wound")),
    ("Mind and omens", ("sanity", "insanity", "humanity", "willpower", "morale", "toll",
                        "omen", "trespasser", "bargain", "concentration")),
    ("Time and turns", ("turn", "initiative", "clock", "timer", "tick", "torch", "wandering",
                        "exploration", "round", "distance", "heat", "chance")),
    ("Rolls and checks", ("check", "test", "roll", "save", "success", "contest", "opposed",
                          "compare", "action", "fortune", "gate", "attempt", "effort", "resolve",
                          "advantage", "disadvantage", "bonus_die", "penalty_die", "push",
                          "assist", "invoke", "reroll", "take10", "take20", "confirm", "focus",
                          "reaction", "thief", "clue", "skill", "footing", "draw_steel",
                          "challenge", "spend")),
)

_DICEBOUND_GROUPS = {
    "open_pool": "Rounds and resolution", "check": "Rounds and resolution",
    "gate": "Rounds and resolution", "attack": "Combat", "boss_attack": "Combat",
    "counter": "Combat", "sanity_toll": "Vitals and omens",
}

_DICEBOUND_WHEN = {
    "open_pool": "The player requests a fresh pool of bound dice.",
    "check": "A play calls for a plain check against a difficulty.",
    "gate": "A play is gated by the room, the target and what the player commits.",
    "attack": "An actor chooses a direct attack.",
    "boss_attack": "A boss rolls a pair of dice against armour.",
    "sanity_toll": "A place or a creature takes a toll on the mind.",
    "counter": "A blow is pending and the player chooses a response.",
}


def group_of(proc: dict, family: str = "") -> str:
    """Where the Engine page files this procedure."""
    if family == "dicebound" and proc.get("id") in _DICEBOUND_GROUPS:
        return _DICEBOUND_GROUPS[proc["id"]]
    if family == "quorum":
        return "Moves and proposals"
    ident = str(proc.get("id") or "").lower()
    for name, words in _GROUPS:
        if any(word in ident for word in words):
            return name
    # Fall back to what its steps do.
    ops = {str(step.get("op")) for step in proc.get("steps") or [] if isinstance(step, dict)}
    if "roll" in ops:
        return "Rolls and checks"
    return "Other rules"


def annotate(document: dict | None, family: str = "") -> dict | None:
    """Give every generated procedure a group and a short 'when' line.

    An author's own `group` and `when` are never replaced.
    """
    if not isinstance(document, dict):
        return document
    for proc in document.get("procedures") or []:
        if not isinstance(proc, dict):
            continue
        if not str(proc.get("group") or "").strip():
            proc["group"] = group_of(proc, family)
        if not str(proc.get("when") or "").strip() and family == "dicebound":
            line = _DICEBOUND_WHEN.get(str(proc.get("id")))
            if line:
                proc["when"] = line
    return document


def for_profile(profile: dict) -> dict | None:
    """The procedure document for this ruleset, or None when it has no rules to run."""
    if not isinstance(profile, dict):
        return None
    family = str(profile.get("family") or "")
    built = annotate(_for_profile(profile), family)
    if not isinstance(built, dict):
        return built
    from .mechanic_procedures import attach
    return attach(built, profile)


def _for_profile(profile: dict) -> dict | None:
    if not isinstance(profile, dict):
        return None
    family = str(profile.get("family") or "")
    if family == "storyteller" or profile.get("sheet") == "storyteller":
        from .procedures import storyteller_document
        return storyteller_document(profile.get("rules") or {})
    if family in ("blank", "") and isinstance(profile.get("kernels"), dict):
        built = kernel_set(profile)
        return built or None
    builder = _BUILDERS.get(family)
    if builder is None:
        return None
    return builder(profile)
