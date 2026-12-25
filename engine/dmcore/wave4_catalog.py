"""Catalog consequences for wave 4 families on a pinned Rust check.

The check program grades the dice. This module spends pools, writes FitD
stress including a resistance cost, fills trauma, ticks a progress clock,
records retained hits, and grants declared facts. The host records the
check and saves those writes together. A refused action raises before any
of those writes. Historical campaigns without a check pin do not call this
module.
"""
from __future__ import annotations

from dataclasses import replace

from .engines import fitd, gumshoe
from .engine import EngineError


PUSH_COST = 2
ASSIST_COST = 1
CLOCK_SIZE = 6
AUCTION_FACT = "auction-rank"
POWER_FACT = "declared-working"
STUFF_FACT = "stuff-lean"
CLUE_EXTRA_FACT = "blotter-extra"


def harm_level(ent) -> int:
    """Highest harm level on the sheet. A list, a number, or a mapping all count."""
    raw = (ent.data or {}).get("harm")
    if raw in (None, "", []):
        return 0
    if isinstance(raw, (int, float)) and not isinstance(raw, bool):
        return max(0, int(raw))
    levels = []
    rows = raw if isinstance(raw, list) else [raw]
    if isinstance(raw, dict):
        rows = list(raw.values())
    for row in rows:
        if isinstance(row, dict):
            try:
                levels.append(int(row.get("level") or 0))
            except (TypeError, ValueError):
                continue
        else:
            try:
                levels.append(int(row))
            except (TypeError, ValueError):
                text = str(row).lower()
                if "fatal" in text:
                    levels.append(4)
                elif "need" in text:
                    levels.append(3)
                elif "die" in text:
                    levels.append(2)
                elif text:
                    levels.append(1)
    return max(levels) if levels else 0


def hunger_rating(ent, rules: dict | None = None) -> int:
    """Hunger dice come from the sheet or the authored rule, never from a family name."""
    data = ent.data or {}
    for key in ("hunger", "Hunger"):
        if key in data and data[key] not in (None, ""):
            try:
                return max(0, int(data[key]))
            except (TypeError, ValueError):
                return 0
    pools = data.get("pools") if isinstance(data.get("pools"), dict) else {}
    if "hunger" in pools:
        try:
            return max(0, int(pools["hunger"]))
        except (TypeError, ValueError):
            return 0
    if rules and rules.get("hunger") not in (None, ""):
        try:
            return max(0, int(rules["hunger"]))
        except (TypeError, ValueError):
            return 0
    return 0


def power_flag(ent) -> int:
    """Authored power flag. A name on the sheet does not raise the flag."""
    data = ent.data or {}
    if "power" in data and data["power"] not in (None, ""):
        try:
            return 1 if int(data["power"]) else 0
        except (TypeError, ValueError):
            return 1 if data["power"] else 0
    if data.get("power_ready") in (True, 1, "1", "true"):
        return 1
    return 0


def prepare(engine, ent, *, ability, difficulty, dc, bonus, penalty, spend, invokes,
            pool, position, effect, focus, purpose, footing_changed, target_rank) -> dict:
    """Adjust the check inputs, or refuse, before any die is drawn."""
    family = (engine._check_spec or {}).get("family")
    kind = str(difficulty or "").strip().lower()
    inputs = {
        "standalone": True,
        "opacity": engine._quorum_state().get("opacity") if engine.supports_quorum else None,
        "ability": ability, "difficulty": difficulty, "dc": dc, "bonus": bonus,
        "penalty": penalty, "spend": spend, "invokes": invokes, "pool": pool,
        "position": position, "effect": effect, "focus": focus, "purpose": purpose,
        "footing_changed": footing_changed, "target_rank": target_rank,
        "harm_level": 0, "hunger": 0, "power": 0, "kept": 0,
    }
    if family == "fitd":
        level = harm_level(ent)
        inputs["harm_level"] = level
        trauma = int(ent.data.get("trauma") or 0)
        max_trauma = int(ent.data.get("max_trauma") or fitd.TRAUMA_MAX)
        max_stress = int(ent.data.get("max_stress") or fitd.STRESS_MAX)
        stress = int(ent.data.get("stress") or 0)
        if kind in ("push", "assist"):
            if trauma >= max_trauma:
                raise EngineError(f"{ent.name} cannot take more trauma")
            cost = PUSH_COST if kind == "push" else ASSIST_COST
            _refuse_stress(ent, cost)
        if kind in ("resist", "resistance", "trauma"):
            if trauma >= max_trauma:
                raise EngineError(f"{ent.name} cannot take more trauma")
        if kind == "trauma" and stress < max_stress:
            raise EngineError(f"{ent.name} has not filled the stress track")
        action = kind in ("", "action", "push") or kind not in (
            "resist", "resistance", "fortune", "assist", "harm", "clock", "trauma",
        )
        if action or kind == "assist":
            if level >= 4:
                raise EngineError(f"{ent.name} is fatally harmed and cannot act")
        if action:
            if level >= 3 and str(purpose or "").strip().lower() != "help":
                raise EngineError(f"{ent.name} needs help to act")
        if kind in ("harm", "clock", "trauma"):
            inputs["difficulty"] = kind
    elif family == "gumshoe":
        paid = max(0, int(spend or 0))
        rating = _rating(ent, ability)
        if kind in ("clue", "investigate", "look") and paid:
            if rating < paid:
                raise EngineError(f"{ent.name} cannot spend {paid} from {ability}")
        elif paid and kind not in ("contest", "damage"):
            if rating < paid:
                raise EngineError(f"{ent.name} cannot spend {paid} from {ability}")
    elif family == "amber":
        inputs["power"] = power_flag(ent)
        if kind == "power" and inputs["power"] < 1:
            raise EngineError(f"{ent.name} has no declared power")
        leftover = (ent.data or {}).get("stuff")
        if leftover not in (None, ""):
            inputs["stuff"] = _int(leftover, 0)
        if kind == "auction":
            if dc is not None:
                bid = _int(dc, 0)
            elif pool is not None:
                bid = _int(pool, 0)
            else:
                bid = _int(target_rank, 0)
            if bid < 1:
                raise EngineError("an auction bid must be at least 1")
            inputs["dc"] = bid
            inputs["target_rank"] = bid
            inputs["pool"] = bid
    elif family == "storyteller":
        inputs["hunger"] = hunger_rating(ent, (engine._check_spec or {}).get("rules"))
    elif family == "pool":
        data = ent.data or {}
        if kind == "push":
            if int(data.get("rolled") or 0) < 1:
                raise EngineError(f"{ent.name} has no roll to push")
            if int(data.get("pushed") or 0) > 0:
                raise EngineError(f"{ent.name} has already pushed this roll")
            kept = max(0, int(data.get("kept") or 0))
            size = max(0, int(data.get("pool_size") or 0))
            inputs["kept"] = kept
            if pool is None and size:
                inputs["pool"] = size
            inputs["difficulty"] = "push"
    return inputs


def apply(engine, ent, outcome, *, ability, difficulty, spend, dc, pool, effect, purpose):
    """Write catalog consequences after a successful check grade."""
    family = (engine._check_spec or {}).get("family")
    kind = str(difficulty or "").strip().lower()
    if family == "fitd":
        _apply_fitd(engine, ent, outcome, kind=kind, effect=effect, dc=dc)
    elif family == "gumshoe":
        _apply_gumshoe(engine, ent, outcome, ability=ability, kind=kind, spend=spend)
    elif family == "amber":
        _apply_amber(engine, ent, outcome, kind=kind, dc=dc, pool=pool)
    elif family == "pool":
        outcome = _apply_year_zero(engine, ent, outcome, kind=kind)
    return outcome


def _apply_fitd(engine, ent, outcome, *, kind, effect, dc):
    if kind in ("push", "assist"):
        cost = PUSH_COST if kind == "push" else ASSIST_COST
        _write_stress(ent, cost)
    if kind in ("resist", "resistance"):
        detail = outcome.detail or {}
        if detail.get("critical"):
            _write_stress(ent, -int(detail.get("clear") or 1))
        else:
            _write_stress(ent, int(detail.get("stress") or 0))
    if kind == "harm":
        requested = 1 if dc in (None, "") else max(1, _int(dc, 1))
        harm = _harm_rows(ent.data.get("harm"))
        harm.append(fitd.harm_level(requested))
        ent.data["harm"] = harm
    if kind == "trauma":
        _write_stress(ent, max(0, int(ent.data.get("max_stress") or fitd.STRESS_MAX)))
    if kind == "clock":
        ticks = _int(dc, 0) if dc not in (None, "") else fitd.clock_ticks(effect or "standard")
        _tick_clock(engine, ticks)
        return
    if outcome.success and kind not in (
        "resist", "resistance", "fortune", "assist", "harm", "trauma",
    ):
        ticks = int((outcome.detail or {}).get("clock_ticks") or fitd.clock_ticks(
            effect or "standard", critical=outcome.level == "critical"))
        _tick_clock(engine, ticks)


def _apply_gumshoe(engine, ent, outcome, *, ability, kind, spend):
    paid = max(0, int(spend or 0))
    if not paid:
        return
    if kind in ("clue", "investigate", "look"):
        section = _rating_section(ent, ability)
        if section:
            _spend_map(ent, section, ability, paid)
            if outcome.success:
                _grant(engine, ent, CLUE_EXTRA_FACT)
    elif kind not in ("contest", "damage"):
        section = _rating_section(ent, ability)
        if section:
            _spend_map(ent, section, ability, paid)


def _apply_amber(engine, ent, outcome, *, kind, dc, pool):
    if kind == "power" and outcome.success:
        _grant(engine, ent, POWER_FACT)
    if kind == "auction" and outcome.success:
        ranks = dict(ent.data.get("ranks") or {})
        attr = str((outcome.detail or {}).get("attribute") or "Warfare")
        ranks[attr] = _int((outcome.detail or {}).get("rank"), 0)
        ent.data["ranks"] = ranks
        _grant(engine, ent, AUCTION_FACT)
    if kind == "stuff":
        leftover = ent.data.get("stuff")
        if leftover not in (None, ""):
            ent.data["stuff"] = _int(leftover, 0)
        _grant(engine, ent, STUFF_FACT)


def _apply_year_zero(engine, ent, outcome, *, kind):
    hits = int(outcome.total or 0)
    faces = list((outcome.detail or {}).get("dice") or [])
    if kind == "push":
        kept = max(0, int(ent.data.get("kept") or 0))
        hits = int((outcome.detail or {}).get("kept") or (kept + len(
            [face for face in faces if int(face) >= 6]
        )))
        ent.data["kept"] = hits
        ent.data["pushed"] = 1
        ent.data["attribute_damage"] = int(ent.data.get("attribute_damage") or 0) + 1
        detail = dict(outcome.detail or {})
        detail["kept"] = hits
        detail["retained"] = kept
        need = max(1, int(detail.get("need") or 1))
        success = hits >= need
        return replace(
            outcome, total=hits, success=success,
            level=("exceptional" if hits >= need + 2 else "success") if success else "fail",
            detail=detail,
        )
    ent.data["kept"] = hits
    ent.data["rolled"] = 1
    ent.data["pushed"] = 0
    ent.data["pool_size"] = len(faces) or int(ent.data.get("pool_size") or 0)
    return outcome


def _refuse_stress(ent, cost: int) -> None:
    current = int(ent.data.get("stress") or 0)
    trauma = int(ent.data.get("trauma") or 0)
    max_stress = int(ent.data.get("max_stress") or fitd.STRESS_MAX)
    max_trauma = int(ent.data.get("max_trauma") or fitd.TRAUMA_MAX)
    filled = fitd.apply_stress(
        current, cost, max_stress=max_stress, trauma=trauma, max_trauma=max_trauma)
    if filled["retired"] and trauma >= max_trauma:
        raise EngineError(f"{ent.name} cannot take more trauma")
    if current + cost > max_stress and trauma + 1 > max_trauma:
        raise EngineError(f"{ent.name} cannot take more trauma")


def _write_stress(ent, amount: int) -> None:
    current = int(ent.data.get("stress") or 0)
    trauma = int(ent.data.get("trauma") or 0)
    max_stress = int(ent.data.get("max_stress") or fitd.STRESS_MAX)
    max_trauma = int(ent.data.get("max_trauma") or fitd.TRAUMA_MAX)
    filled = fitd.apply_stress(
        current, amount, max_stress=max_stress, trauma=trauma, max_trauma=max_trauma)
    ent.data["stress"] = filled["stress"]
    ent.data["trauma"] = filled["trauma"]
    if filled["taken_out"]:
        conditions = list(ent.data.get("conditions") or [])
        if "taken out" not in conditions:
            conditions.append("taken out")
        ent.data["conditions"] = conditions


def _tick_clock(engine, ticks: int) -> None:
    loc_id = engine.campaign.current_location
    loc = engine.campaign.entities.get(loc_id) if loc_id else None
    if loc is None:
        clock = dict(engine.campaign.procedure_state.get("progress_clock") or {
            "filled": 0, "size": CLOCK_SIZE,
        })
        size = max(1, int(clock.get("size") or CLOCK_SIZE))
        filled = min(size, int(clock.get("filled") or 0) + max(0, int(ticks)))
        engine.campaign.procedure_state["progress_clock"] = {
            "filled": filled, "size": size, "full": filled >= size,
        }
        return
    clock = dict(loc.data.get("progress_clock") or {"filled": 0, "size": CLOCK_SIZE})
    size = max(1, int(clock.get("size") or CLOCK_SIZE))
    filled = min(size, int(clock.get("filled") or 0) + max(0, int(ticks)))
    loc.data["progress_clock"] = {"filled": filled, "size": size, "full": filled >= size}


def _harm_rows(raw) -> list:
    """Keep earlier harm whether the sheet stored a list, a number, a mapping, or text."""
    if raw in (None, "", []):
        return []
    if isinstance(raw, list):
        return list(raw)
    if isinstance(raw, dict):
        return list(raw.values())
    return [raw]


def _rating_section(ent, ability: str) -> str | None:
    data = ent.data or {}
    want = str(ability or "").strip().lower()
    for section in (
        "investigative", "general", "skills", "abilities", "attributes",
        "actions", "pools", "ranks",
    ):
        table = data.get(section) or {}
        if not isinstance(table, dict):
            continue
        if any(str(name).strip().lower() == want for name in table):
            return section
    return None


def _spend_map(ent, section: str, ability: str, amount: int) -> None:
    table = dict(ent.data.get(section) or {})
    key = None
    want = str(ability or "").strip().lower()
    for name in table:
        if str(name).strip().lower() == want:
            key = name
            break
    if key is None:
        raise EngineError(f"{ent.name} has no rating for {ability}")
    current = int(table[key] or 0)
    if current < amount:
        raise EngineError(f"{ent.name} cannot spend {amount} from {ability}")
    table[key] = current - amount
    ent.data[section] = table


def _grant(engine, ent, fact_id: str) -> None:
    known = ent.data.setdefault("known_facts", [])
    if fact_id not in known:
        known.append(fact_id)
    facts = engine.campaign.facts
    if not any(
        getattr(row, "id", None) == fact_id
        or (isinstance(row, dict) and row.get("id") == fact_id)
        for row in facts
    ):
        from .state import Fact
        facts.append(Fact(id=fact_id, kind="character", text=fact_id, known_by=[ent.id]))


def _rating(ent, ability: str) -> int:
    data = ent.data or {}
    want = str(ability or "").strip().lower()
    for section in (
        "investigative", "general", "skills", "abilities", "attributes",
        "actions", "pools", "ranks",
    ):
        table = data.get(section) or {}
        if not isinstance(table, dict):
            continue
        for name, value in table.items():
            if str(name).strip().lower() == want:
                try:
                    return int(value)
                except (TypeError, ValueError):
                    return 0
    return 0


def _int(value, default=0) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default
