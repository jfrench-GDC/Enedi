"""Family-aware roll theater envelopes for the phone desk.

Dicebound already ships a gate-shaped ``last_gate``. Wave 1 families need the
same cover→reveal loop with their own dice metaphor. This module builds a
shared ``last_theater`` dict from engine results; ``last_gate`` stays as a
compatible alias for d20 / Dicebound clients.
"""
from __future__ import annotations

from typing import Any


def _outcome_label(level: str | None, success: bool | None) -> str:
    if level:
        return str(level)
    if success is True:
        return "success"
    if success is False:
        return "fail"
    return ""


def from_gate(gate: dict, *, family: str = "dicebound") -> dict:
    """Wrap an existing Dicebound gate as a theater envelope."""
    g = dict(gate or {})
    mode = "d20"
    out = {
        "family": family or "dicebound",
        "mode": mode,
        "action": g.get("action") or g.get("ability") or "",
        "outcome": g.get("outcome") or "",
        "natural": g.get("d20"),
        "total": g.get("total"),
        "target": g.get("effective_dc") or g.get("base_dc"),
        "dice": [g["d20"]] if g.get("d20") is not None else [],
        "d20": g.get("d20"),
        "proficiency": g.get("proficiency"),
        "excess": g.get("excess"),
        "effective_dc": g.get("effective_dc"),
        "partial": g.get("partial"),
        "bands": g.get("bands") or {},
        "ability": g.get("ability"),
        "note": g.get("note") or "",
        "sfx": g.get("sfx"),
        "omen": g.get("omen"),
        "base_dc": g.get("base_dc"),
    }
    # Keep every gate field for gateHtml / gateMathHtml.
    for k, v in g.items():
        out.setdefault(k, v)
    return out


def from_check(result: dict, *, family: str | None = None) -> dict | None:
    """Build a theater envelope from a ``kind: check`` engine result."""
    res = result.get("result") if isinstance(result.get("result"), dict) else {}
    if not res and result.get("kind") != "check":
        return None
    fam = str(family or res.get("family") or result.get("family") or "").strip().lower()
    ability = str(result.get("ability") or res.get("ability") or "check")
    note = str(result.get("note") or result.get("text") or "")

    if fam in ("brp", "coc7") or res.get("tens") is not None:
        return _percentile(res, ability=ability, note=note, family=fam or "brp")

    if fam in ("fate", "contextbound"):
        return _fudge(res, ability=ability, note=note, family=fam or "fate")

    if fam == "quorum":
        return _d6(res, ability=ability, note=note, family="quorum")

    # Infer 4dF from dice faces when family was omitted.
    faces = res.get("dice") or []
    if (isinstance(faces, list) and len(faces) == 4
            and all(isinstance(d, (int, float)) and -1 <= int(d) <= 1 for d in faces)):
        return _fudge(res, ability=ability, note=note, family=fam or "fate")

    if fam in ("storyteller", "pool") or _looks_like_hits(res):
        return _hits(
            res,
            ability=ability,
            note=note,
            family=fam or ("storyteller" if res.get("successes") is not None else "pool"),
        )

    return _d20(res, ability=ability, note=note, family=fam or "ember",
                dc=result.get("dc") or res.get("dc"))


def from_quorum_move(result: dict) -> dict | None:
    """Protocol beat (diceless) or Retrieve d6 theater."""
    if result.get("kind") != "quorum_move":
        return None
    move = str(result.get("move") or "")
    op = str(result.get("op") or "")
    note_bits = []
    if result.get("attention_spent"):
        note_bits.append(f"Attention -{result['attention_spent']}")
    if result.get("attention") is not None:
        note_bits.append(f"now {result['attention']}")
    if result.get("digest"):
        note_bits.append(f"digest {result['digest']}")
    if result.get("pulse_closed"):
        note_bits.append("Pulse closed")
    note = "; ".join(note_bits)

    if op == "reveal_fact" or (not op and move == "retrieve"):
        check = (result.get("check") or {}) if isinstance(result.get("check"), dict) else {}
        opacity = result.get("opacity")
        if check:
            env = _d6(check, ability="Retrieve", note=note, family="quorum")
            if opacity is not None:
                env["target"] = opacity
            if result.get("fact"):
                fact = result["fact"]
                env["note"] = (env.get("note") or "")
                bit = fact.get("text") or fact.get("id") or "fact retrieved"
                env["note"] = (f"{env['note']}; {bit}" if env["note"] else str(bit))
            elif result.get("note"):
                env["note"] = result["note"]
            return env
        # Fall through to protocol if no check payload.

    bands = {
        "success": _quorum_success_prose(move, result),
        "fail": "The move did not land.",
    }
    outcome = "success"
    if (op == "reveal_fact" or move == "retrieve") and isinstance(result.get("check"), dict):
        outcome = "success" if result["check"].get("success") else "fail"
    return {
        "family": "quorum",
        "mode": "protocol",
        "action": move.capitalize() if move else "Protocol",
        "outcome": outcome,
        "natural": None,
        "total": None,
        "target": None,
        "dice": [],
        "bands": bands,
        "ladder": {},
        "grades": {},
        "note": note or result.get("note") or "",
        "move": move,
        "attention_spent": result.get("attention_spent"),
        "attention": result.get("attention"),
        "digest": result.get("digest"),
        "drift": result.get("drift"),
        "ticks": result.get("ticks"),
        "sfx": result.get("sfx"),
    }


def from_attack(result: dict, *, family: str | None = None) -> dict | None:
    """d20 attack theater from ``kind: attack``."""
    res = result.get("result") if isinstance(result.get("result"), dict) else {}
    if not res:
        return None
    hit = bool(res.get("hit"))
    outcome = "crit" if res.get("critical") else ("success" if hit else "fail")
    if res.get("fumble"):
        outcome = "fail"
    ac = res.get("ac")
    natural = res.get("natural")
    total = res.get("total")
    dmg = res.get("damage")
    note = ""
    if hit and dmg:
        note = f"{dmg} damage"
    bands = {
        "success": "The strike connects." + (f" {note}." if note else ""),
        "fail": "The strike misses.",
    }
    return {
        "family": family or "ember",
        "mode": "d20",
        "action": "Attack",
        "outcome": outcome,
        "natural": natural,
        "total": total,
        "target": ac,
        "dice": [natural] if natural is not None else [],
        "d20": natural,
        "effective_dc": ac,
        "bands": bands,
        "note": note,
        "hit": hit,
        "damage": dmg,
    }


def from_strike(result: dict, *, family: str | None = None) -> dict | None:
    """Bare-fist theater: natural d20 vs AC."""
    if result.get("kind") not in ("strike", None) and "d20" not in result:
        if result.get("kind") != "strike":
            return None
    natural = result.get("d20")
    if natural is None:
        return None
    hit = bool(result.get("hit"))
    ac = result.get("ac")
    dmg = result.get("damage")
    outcome = "crit" if result.get("critical") else ("success" if hit else "fail")
    note = f"{dmg} damage" if hit and dmg else ""
    bands = {
        "success": "The fist connects." + (f" {note}." if note else ""),
        "fail": "The fist misses.",
    }
    return {
        "family": family or "dicebound",
        "mode": "d20",
        "action": "Bare fist",
        "outcome": outcome,
        "natural": natural,
        "total": natural,
        "target": ac,
        "dice": [natural],
        "d20": natural,
        "effective_dc": ac,
        "bands": bands,
        "note": note,
        "hit": hit,
        "damage": dmg,
    }


def from_use_ability(result: dict, *, family: str | None = None) -> dict | None:
    """Card play: prefer the gate; otherwise a hit/miss envelope for auto damage."""
    if result.get("gate"):
        env = from_gate(result["gate"], family=family or "dicebound")
        dealt = result.get("damage")
        if dealt:
            env["note"] = (env.get("note") or "")
            bit = f"{dealt} damage"
            env["note"] = f"{env['note']}; {bit}" if env["note"] else bit
        return env
    # Ungated slash (e.g. quick_slash): no to-hit die — surface the damage die.
    if result.get("kind") not in ("use_ability", "improvise"):
        return None
    dealt = int(result.get("damage") or 0)
    outcome = str(result.get("result") or ("success" if dealt else "done"))
    if outcome == "done":
        outcome = "success" if dealt else "fail"
    label = result.get("ability") or "Play"
    item = result.get("item_name") or result.get("item") or ""
    action = f"{item}.{label}" if item else str(label)
    faces = list(result.get("damage_dice") or [])
    face = faces[0] if faces else None
    bands = {
        "success": f"Lands for {dealt} damage." if dealt else "The play lands.",
        "fail": "No damage.",
        "partial": "A glancing blow.",
    }
    return {
        "family": family or "dicebound",
        "mode": "d6" if face is not None else "d20",
        "action": action,
        "outcome": outcome if outcome in bands else ("success" if dealt else "fail"),
        "natural": face,
        "total": dealt or None,
        "target": None,
        "dice": faces,
        "d20": face,
        "bands": bands,
        "note": f"{dealt} damage" if dealt else "",
        "damage": dealt,
        "die_sides": 6 if face is not None else None,
    }


def _affordable_reactions(pending: dict, pool: dict | None) -> list[dict]:
    """Reactions this pool can still pay for. A used reaction is gone."""
    used = {str(item) for item in (pending.get("used") or [])}
    bank = pool or {}
    offered = []
    for reaction in pending.get("reactions") or []:
        if not isinstance(reaction, dict):
            continue
        ident = str(reaction.get("id") or "")
        if ident and ident in used:
            continue
        cost = reaction.get("cost") or {}
        if not isinstance(cost, dict):
            cost = {}
        if any(int(bank.get(attr, 0) or 0) < int(amount or 0) for attr, amount in cost.items()):
            continue
        offered.append(reaction)
    return offered


def _reaction_cost(reaction: dict) -> str:
    cost = reaction.get("cost") or {}
    if not isinstance(cost, dict) or not cost:
        return "Free"
    return ", ".join(
        f"{attr} {int(amount)}"
        for attr, amount in cost.items()
        if int(amount or 0) > 0
    ) or "Free"


def _incoming_band(pending: dict, pool: dict | None, *, hit: bool) -> str:
    """Name only the reactions the dice can pay, with their costs."""
    if not hit:
        if pending.get("defence"):
            return "You slip it."
        return "Would miss — you can still take it, or let it go."
    if pending.get("defence"):
        return "Still hits — spend more or take it."
    offered = _affordable_reactions(pending, pool)
    if not offered:
        return "Would hit — take the blow."
    named = [
        f"{reaction.get('name') or reaction.get('id') or 'React'} · {_reaction_cost(reaction)}"
        for reaction in offered
    ]
    if len(named) == 1:
        listed = named[0]
    else:
        listed = ", ".join(named[:-1]) + ", or " + named[-1]
    return f"Would hit — {listed}, or take the blow."


def from_incoming(pending: dict, *, family: str | None = None, pool: dict | None = None) -> dict | None:
    """Enemy counter d20 staged in the reaction window."""
    if not isinstance(pending, dict) or pending.get("d20") is None:
        return None
    natural = pending.get("d20")
    faces = list(pending.get("dice") or ([natural] if natural is not None else []))
    to_hit = int(pending.get("to_hit") or 0)
    total = int(pending.get("total") or (natural + to_hit))
    ac = pending.get("effective_ac", pending.get("ac"))
    would = bool(pending.get("would_hit"))
    who = pending.get("attacker_name") or "Enemy"
    tier = str(pending.get("tier") or "").strip().lower()
    boss = tier == "boss" or str(pending.get("die") or "").lower() == "boss"
    die = "boss" if boss else "enemy"
    bands = {
        "success": _incoming_band(pending, pool, hit=True),
        "fail": _incoming_band(pending, pool, hit=False),
    }
    note_faces = " · ".join(str(d) for d in faces) if len(faces) > 1 else str(natural)
    attack_name = str(pending.get("attack_name") or "").strip()
    action = f"{who} · {attack_name}" if attack_name else f"{who} strikes"
    table_bit = ""
    if pending.get("table_total") is not None and len(faces) > 1:
        table_bit = f" · table {pending.get('table_total')}"
    return {
        "family": family or "dicebound",
        "mode": "d20",
        "action": action,
        "outcome": "success" if would else "fail",
        "natural": natural,
        "total": total,
        "target": ac,
        "dice": faces,
        "d20": natural,
        "proficiency": to_hit,
        "effective_dc": ac,
        "bands": bands,
        "note": f"d20 {note_faces}" + (f" {to_hit:+d}" if to_hit else "")
                + f" vs AC {ac}{table_bit}{_choice_bit(pending)}",
        "incoming": True,
        "enemy": True,
        "tier": tier or None,
        "die": die,
        "die_label": pending.get("die_label") or ("Boss Die" if boss else "Enemy Die"),
        "attack_id": pending.get("attack_id") or None,
        "attack_name": attack_name or None,
        "attack_line": pending.get("attack_line") or None,
        "attack_choice": pending.get("attack_choice") or None,
    }


def _choice_bit(blow: dict) -> str:
    """`` · d6 6 → Heavy Blow`` when the foe's attack was picked by its selection die."""
    pick = blow.get("attack_choice")
    if not isinstance(pick, dict) or pick.get("face") is None:
        return ""
    return f" · {pick.get('die')} {pick.get('face')} → {pick.get('attack_name') or pick.get('attack_id')}"


def from_enemy_attack(result: dict, *, family: str | None = None) -> dict | None:
    """Resolved enemy blow: show the same d20 with final hit/miss + damage."""
    if result.get("kind") not in ("enemy_attack", "resolve") and result.get("d20") is None:
        if result.get("kind") != "enemy_attack":
            return None
    natural = result.get("d20")
    if natural is None:
        return None
    faces = list(result.get("dice") or [natural])
    hit = bool(result.get("hit"))
    ac = result.get("effective_ac", result.get("ac"))
    to_hit = int(result.get("to_hit") or 0)
    total = int(result.get("total") or (natural + to_hit))
    dmg = int(result.get("damage") or 0)
    who = result.get("attacker_name") or "Enemy"
    tier = str(result.get("tier") or "").strip().lower()
    boss = tier == "boss" or str(result.get("die") or "").lower() == "boss"
    attack_name = str(result.get("attack_name") or "").strip()
    attack_line = str(result.get("attack_line") or "").strip()
    hit_band = f"Hits for {dmg} damage." if dmg else "Hits."
    if attack_line and hit:
        hit_band = f"{attack_line} {hit_band}".strip()
    bands = {
        "success": hit_band,
        "fail": "Misses.",
    }
    return {
        "family": family or "dicebound",
        "mode": "d20",
        "action": f"{who} · {attack_name}" if attack_name else f"{who} strikes",
        "outcome": "success" if hit else "fail",
        "natural": natural,
        "total": total,
        "target": ac,
        "dice": faces,
        "d20": natural,
        "proficiency": to_hit,
        "effective_dc": ac,
        "bands": bands,
        "note": f"{dmg} damage" if hit and dmg else ("hit" if hit else "miss"),
        "hit": hit,
        "damage": dmg,
        "enemy": True,
        "kind": "enemy_attack",
        "tier": tier or None,
        "die": "boss" if boss else "enemy",
        "die_label": result.get("die_label") or ("Boss Die" if boss else "Enemy Die"),
        "attack_id": result.get("attack_id") or None,
        "attack_name": attack_name or None,
        "attack_line": attack_line or None,
        "attack_choice": result.get("attack_choice") or None,
        # The attack die was rolled when the blow was staged. Resolving it
        # shows that face; it does not tumble a second enemy d20.
        "tumble": False,
    }


def from_reaction(result: dict, *, family: str | None = None) -> dict | None:
    """Player action die for Block / Dodge / Cover. Not an enemy strike."""
    if not isinstance(result, dict):
        return None
    roll = result.get("counter") if isinstance(result.get("counter"), dict) else result
    natural = roll.get("d20")
    if natural is None:
        return None
    success = bool(roll.get("success"))
    name = str(roll.get("name") or result.get("reaction") or "React")
    note = str(roll.get("note") or "")
    # D-038: a failed counter is final, so no band hints at another try.
    lands = str(roll.get("text") or "") or f"You failed to {name.lower()} — the blow lands."
    if success and roll.get("slipped"):
        ok = note or f"{name} holds. You slip the blow."
        bad = lands
    elif success:
        ok = note or f"{name} holds."
        bad = lands
    else:
        ok = f"{name} holds. You slip the blow."
        bad = note or lands
    prof = int(roll.get("proficiency") or 0)
    return {
        "family": family or "dicebound",
        "mode": "d20",
        "action": name,
        "outcome": "success" if success else "fail",
        "natural": natural,
        "total": roll.get("total"),
        "target": roll.get("dc"),
        "dice": list(roll.get("dice") or [natural]),
        "d20": natural,
        "proficiency": prof,
        "excess": int(roll.get("excess") or 0),
        "effective_dc": roll.get("dc"),
        "bands": {"success": ok, "fail": bad},
        "note": note,
        "die": "player",
        "die_label": roll.get("die_label") or "Action Die",
        "kind": "react",
    }


def theater_from_result(result: dict, *, family: str | None = None) -> dict | None:
    """Pick the right adapter for an engine result dict."""
    if not isinstance(result, dict):
        return None
    kind = result.get("kind")
    if result.get("gate"):
        return from_gate(result["gate"], family=family or "dicebound")
    if kind == "react":
        return from_reaction(result, family=family)
    if kind == "quorum_move":
        return from_quorum_move(result)
    if kind == "attack":
        return from_attack(result, family=family)
    if kind == "strike":
        return from_strike(result, family=family)
    if kind in ("use_ability", "improvise"):
        return from_use_ability(result, family=family)
    if kind == "enemy_attack":
        return from_enemy_attack(result, family=family)
    if kind == "check":
        return from_check(result, family=family)
    return None


def as_gate_alias(theater: dict | None) -> dict | None:
    """Project a theater envelope back to a gate-shaped dict for legacy clients.

    Percentile / fudge / protocol still set ``d20`` to the natural face when
    present so the existing tumble animation has a number to land on.
    """
    if not theater:
        return None
    g = dict(theater)
    if g.get("d20") is None and g.get("natural") is not None:
        g["d20"] = g["natural"]
    if g.get("effective_dc") is None and g.get("target") is not None:
        g["effective_dc"] = g["target"]
    if g.get("outcome") and not g.get("bands"):
        g.setdefault("bands", {})
    return g


def _looks_like_hits(res: dict) -> bool:
    """True when the check payload is a success-count pool, not d20 / 4dF."""
    faces = res.get("dice")
    if not isinstance(faces, list) or len(faces) < 1:
        return False
    if res.get("successes") is None and res.get("hits") is None and "sides" not in res:
        return False
    # Fudge faces are -1/0/1; hits pools are positive faces on a die.
    if all(isinstance(d, (int, float)) and -1 <= int(d) <= 1 for d in faces):
        return False
    return all(isinstance(d, (int, float)) and int(d) >= 1 for d in faces)


def _hits(res: dict, *, ability: str, note: str, family: str) -> dict:
    """Storyteller / authored pool: N dice, count faces ≥ threshold as successes."""
    faces = [int(d) for d in (res.get("dice") or []) if isinstance(d, (int, float))]
    fam = str(family or "").strip().lower() or "pool"
    if fam == "storyteller":
        sides = 10
        threshold = res.get("difficulty")
        if threshold is None:
            threshold = res.get("dc")
        threshold = int(threshold) if threshold not in (None, "") else 6
        successes = res.get("successes")
        if successes is None:
            successes = res.get("total")
        successes = int(successes) if successes is not None else 0
        success_on = threshold
    else:
        sides = int(res.get("sides") or 6)
        sides = max(2, min(100, sides))
        threshold = res.get("difficulty")
        if threshold is None:
            threshold = res.get("dc")
        threshold = int(threshold) if threshold not in (None, "") else int(
            res.get("success_on") or sides
        )
        success_on = int(res.get("success_on") or threshold)
        hits = res.get("hits")
        if isinstance(hits, list):
            successes = len(hits)
        else:
            successes = res.get("successes")
            if successes is None:
                successes = res.get("total")
            successes = int(successes) if successes is not None else sum(
                1 for face in faces if face >= success_on
            )

    outcome = _outcome_label(res.get("level"), res.get("success"))
    if outcome in ("", "tie") and res.get("success") is not None:
        outcome = "success" if res.get("success") else "fail"

    bands = {
        "exceptional": "Five or more successes — exceptional.",
        "complete": "Three or more successes.",
        "marginal": "One or two successes.",
        "success": f"At least one face ≥ {success_on}.",
        "fail": f"No faces reached {success_on}.",
        "botch": "No successes left and a 1 — botch.",
    }
    if fam == "pool":
        need = int(res.get("need") or 1)
        bands = {
            "exceptional": f"Well above the {need} hit{'s' if need != 1 else ''} needed.",
            "success": f"At least {need} face{'s' if need != 1 else ''} ≥ {success_on}.",
            "fail": f"Fewer than {need} hit{'s' if need != 1 else ''} on {success_on}+.",
        }

    env = {
        "family": fam,
        "mode": "hits",
        "action": ability,
        "ability": ability,
        "outcome": outcome,
        "total": successes,
        "successes": successes,
        "target": threshold,
        "difficulty": threshold,
        "success_on": success_on,
        "dice": faces,
        "sides": sides,
        "pool": len(faces),
        "effective_dc": threshold,
        "bands": bands,
        "note": note,
        "margin": res.get("margin"),
        "raw_successes": res.get("raw_successes"),
        "ones": res.get("ones"),
        "again": res.get("again"),
        "hits": res.get("hits"),
        "need": res.get("need"),
        "read": res.get("read"),
    }
    # Do not set d20 / natural to a single face — clients must tumble the full pool.
    return env


def _d20(res: dict, *, ability: str, note: str, family: str, dc: Any = None) -> dict:
    natural = res.get("natural")
    total = res.get("total")
    target = dc if dc is not None else res.get("dc") or res.get("difficulty")
    if isinstance(target, str):
        target = None
    success = res.get("success")
    outcome = _outcome_label(res.get("level"), success)
    if outcome in ("", "tie") and success is not None:
        outcome = "success" if success else "fail"
    bands = {
        "success": f"Clear DC {target}." if target is not None else "Succeed.",
        "fail": f"Below DC {target}." if target is not None else "Fail.",
    }
    return {
        "family": family,
        "mode": "d20",
        "action": ability,
        "ability": ability,
        "outcome": outcome,
        "natural": natural,
        "total": total,
        "target": target,
        "dice": [natural] if natural is not None else [],
        "d20": natural,
        "modifier": res.get("modifier"),
        "proficiency": res.get("modifier"),
        "effective_dc": target,
        "bands": bands,
        "note": note,
        "margin": res.get("margin"),
    }


def _percentile(res: dict, *, ability: str, note: str, family: str) -> dict:
    roll = res.get("roll", res.get("natural"))
    value = res.get("value")
    level = str(res.get("level") or ("success" if res.get("success") else "fail"))
    difficulty = res.get("difficulty") or "regular"
    extreme_cut = str(int(value) // 5) if value else "-"
    hard_cut = str(int(value) // 2) if value else "-"
    grades = {
        "critical": "01 - critical",
        "extreme": "<= %s - extreme" % extreme_cut,
        "hard": "<= %s - hard" % hard_cut,
        "regular": "<= %s - regular" % value,
        "fail": "> %s - fail" % value,
        "fumble": "96-00 - fumble",
    }
    bands = {k: v for k, v in grades.items()}
    return {
        "family": family or "brp",
        "mode": "percentile",
        "action": ability,
        "ability": ability,
        "outcome": level,
        "natural": roll,
        "total": roll,
        "target": res.get("dc") or value,
        "dice": [roll] if roll is not None else [],
        "d20": roll,  # tumble face; client switches glyph for percentile
        "value": value,
        "difficulty": difficulty,
        "grades": grades,
        "bands": bands,
        "tens": res.get("tens"),
        "units": res.get("units"),
        "note": note,
        "effective_dc": res.get("dc") or value,
    }


def _fudge(res: dict, *, ability: str, note: str, family: str) -> dict:
    faces = list(res.get("dice") or [])
    shifts = res.get("shifts", res.get("margin"))
    opposition = res.get("difficulty")
    if isinstance(opposition, str):
        opposition = 0
    level = str(res.get("level") or ("success" if res.get("success") else "fail"))
    ladder = {
        "fail": "Fail (negative shifts)",
        "tie": "Tie (0 shifts)",
        "success": "Succeed (1-2 shifts)",
        "style": "Succeed with style (3+)",
    }
    bands = dict(ladder)
    glyph = "".join({-1: "-", 0: ".", 1: "+"}.get(int(d), "?") for d in faces) or "...."
    return {
        "family": family or "fate",
        "mode": "fudge",
        "action": ability,
        "ability": ability,
        "outcome": level,
        "natural": res.get("natural"),
        "total": res.get("total"),
        "target": opposition,
        "dice": faces,
        "d20": glyph,  # settle face shows 4dF glyphs
        "shifts": shifts,
        "invokes": res.get("invokes"),
        "skill": res.get("skill"),
        "ladder": ladder,
        "bands": bands,
        "note": note,
        "effective_dc": opposition,
        "modifier": res.get("modifier"),
    }


def _d6(res: dict, *, ability: str, note: str, family: str) -> dict:
    natural = res.get("natural")
    total = res.get("total")
    target = res.get("difficulty")
    if isinstance(target, str):
        target = None
    outcome = _outcome_label(res.get("level"), res.get("success"))
    bands = {
        "success": f"Beat opacity {target}." if target is not None else "Retrieve succeeds.",
        "fail": f"Opacity {target} holds." if target is not None else "Retrieve fails.",
        "style": "Clean retrieve - style.",
    }
    return {
        "family": family or "quorum",
        "mode": "d6",
        "action": ability,
        "ability": ability,
        "outcome": outcome,
        "natural": natural,
        "total": total,
        "target": target,
        "dice": [natural] if natural is not None else [],
        "d20": natural,
        "bands": bands,
        "note": note,
        "effective_dc": target,
        "modifier": res.get("modifier"),
        "margin": res.get("margin"),
    }


def _quorum_success_prose(move: str, result: dict) -> str:
    op = str(result.get("op") or "")
    if (op == "insert_warrant" or (not op and move == "propose")) and result.get("warrant"):
        w = result["warrant"]
        return f"Warrant posted: {w.get('text') or w.get('id')}"
    if (op == "open_challenge" or (not op and move == "challenge")) and result.get("challenge"):
        return f"Challenge on {result['challenge'].get('warrant')}"
    if op == "add_cites" or (not op and move == "cite"):
        return f"Cited {', '.join(result.get('cites') or [])}"
    if op == "seal_frame" or (not op and move == "seal"):
        return f"Sealed digest {result.get('digest') or ''}".strip()
    if op == "wait" or (not op and move == "pass"):
        return "Holding the Pulse."
    if (op == "reveal_fact" or (not op and move == "retrieve")) and result.get("fact"):
        f = result["fact"]
        return f"Retrieved: {f.get('text') or f.get('id')}"
    if op == "amend_warrant" or (not op and move == "revise"):
        return "Warrant revised."
    return "The Frame move resolves."
