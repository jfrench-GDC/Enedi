"""Dicebound catalogue pin and the seated Rust route for new campaigns.

A new Dicebound table keeps its check pin and also stores the procedure
document that opens the pool, edits a face, and strikes. A save whose runtime
has no ``dicebound`` pin stays on the catalog engine. Python does not decide
the pool, the face, or the fist once that pin is present.
"""
from __future__ import annotations

import json
from copy import deepcopy

from .dice import canonical_attribute, normalise_face
from .procedures import construct, document


REVISION = "dicebound-routes-1"
OWNED = ("roll_round", "spend_face", "strike")


def catalog_document(profile: dict | None = None) -> dict:
    """The authored pool, face, and fist decisions for one Dicebound book."""
    from .systems import profile_for

    profile = profile or profile_for("dicebound")
    rules = profile.get("rules") or {}
    attributes = [str(name) for name in (rules.get("attributes") or profile.get("attributes") or [])]
    if not attributes:
        attributes = ["Brawn", "Finesse", "Vision", "Insight"]
    cap = max(1, int(rules.get("face_cap") or 1))
    sides = max(2, int(rules.get("die_sides") or 4))
    starter = ((profile.get("starter_party") or [{}])[0]).get("dice") or []
    dice = []
    for row in starter:
        if not isinstance(row, dict) or not row.get("id"):
            continue
        faces = [normalise_face(face) for face in (row.get("faces") or [])]
        while len(faces) < sides:
            faces.append({})
        dice.append({"id": str(row["id"]), "cap": cap, "faces": faces[:sides]})
    if not dice:
        dice = [{"id": "iron", "cap": cap, "faces": [{} for _ in range(sides)]}]
    resources = [
        {"id": "face_points", "label": "Face points", "min": 0, "max": 99,
         "initial": 0, "owner": "personal"},
        {"id": "proficiency", "label": "Proficiency", "min": 0, "max": 99,
         "initial": 0, "owner": "personal"},
    ]
    opening = construct("open_pool", "Open the pool", [{"op": "pool"}])
    opening["player_action"] = True
    change = construct(
        "change_face", "Change a face",
        [{"op": "face", "resource": "proficiency", "die": dice[0]["id"],
          "index": 0, "attribute": attributes[0]}],
        cost=[{"resource": "face_points", "amount": 1}],
    )
    change["player_action"] = True
    procedures = [opening, change]
    cost = max(1, int(rules.get("fist_cost") or 1))
    damage = max(1, int(rules.get("fist_damage") or 1))
    fumble = int(rules.get("fumble_natural") or 1)
    critical = int(rules.get("crit_natural") or 20)
    for attribute in (rules.get("fist_attributes") or ["Brawn", "Finesse"]):
        name = str(attribute)
        strike = construct(
            f"strike_{name.lower()}", f"Strike with {name}",
            [{"op": "strike", "attribute": name, "damage": damage, "ac": 10,
              "cost": cost, "sides": 20, "auto_hit": critical, "auto_miss": fumble}],
        )
        strike["player_action"] = True
        procedures.append(strike)
    return document(procedures, revision=REVISION, resources=resources, dice=dice)


def catalog_pin(profile: dict | None = None) -> dict:
    from .procedure_play import pin

    doc = catalog_document(profile)
    return pin(doc, doc["revision"])


def pinned(engine) -> dict | None:
    runtime = getattr(engine.campaign, "runtime", None)
    if not isinstance(runtime, dict):
        return None
    held = runtime.get("dicebound")
    if not isinstance(held, dict) or held.get("kind") != "procedures":
        return None
    if not isinstance(held.get("document"), dict):
        return None
    return held


def dispatch(spec: dict, engine) -> dict | None:
    """Run one owned Dicebound verb. ``None`` leaves the catalog path in place."""
    if not isinstance(spec, dict) or spec.get("type") not in OWNED:
        return None
    if pinned(engine) is None:
        return None
    kind = spec["type"]
    if kind == "roll_round":
        return _roll_round(spec, engine)
    if kind == "spend_face":
        return _spend_face(spec, engine)
    return _strike(spec, engine)


def _require_rust(engine) -> None:
    from . import core_bridge
    from .engine import EngineError
    from .procedure_play import ensure_executor

    if not core_bridge.rust_available():
        raise EngineError("The Rust core is not installed")
    if ensure_executor(engine) != core_bridge.RUST:
        raise EngineError("This campaign is not pinned to the Rust executor")


def _actor_dice(engine, actor: str) -> list[dict]:
    ent = engine._resolve(actor)
    aligned = engine._aligned_dice(ent)
    rules = engine._rules()
    cap = max(1, int(rules.get("face_cap") or 1))
    count = int(rules.get("die_count") or len(aligned) or 0)
    unlocked = int(ent.data.get("dice_unlocked", count) or count)
    dice = []
    for die in aligned[:unlocked]:
        if not isinstance(die, dict):
            continue
        dice.append({
            "id": str(die.get("id") or "die"),
            "cap": cap,
            "faces": [normalise_face(face) for face in (die.get("faces") or [])],
        })
    return dice


def _seed(engine, actor: str, *, pool: dict | None = None) -> None:
    ent = engine._resolve(actor)
    state = dict(engine.campaign.procedure_state or {})
    dice = dict(state.get("dice") or {})
    dice[actor] = _actor_dice(engine, actor)
    state["dice"] = dice
    pools = dict(state.get("pool") or {})
    pools[actor] = dict(pool if pool is not None else (ent.data.get("pool") or {}))
    state["pool"] = pools
    values = dict(state.get("values") or {})
    values[json.dumps([actor, "face_points"])] = int(ent.data.get("face_points") or 0)
    proficiency = ent.data.get("proficiency") or {}
    total = sum(int(proficiency.get(name) or 0) for name in proficiency) if isinstance(proficiency, dict) else 0
    values[json.dumps([actor, "proficiency"])] = total
    state["values"] = values
    engine.campaign.procedure_state = state


def _play(engine, actor: str, procedure: str, *, document: dict | None = None,
          target: str | None = None, command_id=None, enemy=None) -> dict:
    from .engine import EngineError
    from .procedure_play import TableRunner, _offer_view, _play_rust, _settle
    from . import core_bridge

    held = pinned(engine)
    previous = engine.procedure_doc
    held_pause = bool(getattr(engine, "hold_roll_pause", False))
    # These catalog verbs already finish inside the action. Draw now so the
    # pool, face, and fist writeback can use the receipt.
    engine.hold_roll_pause = False
    engine.procedure_doc = document or held["document"]
    try:
        runner = TableRunner(engine)
        row = runner.procedures.get(procedure)
        if enemy is None:
            return _play_rust(engine, runner, actor, procedure, row, command_id, target)
        pending = engine.campaign.procedure_state.get("pending")
        runner.ensure_actor(actor)
        view = _offer_view(engine, runner, actor, pending)
        here = view.get("location") or ""
        seats = list(view.get("seats") or [])
        seats.append({
            "id": enemy.id, "name": enemy.name, "kind": "pc",
            "alive": bool(enemy.alive()), "location": here, "hidden": False,
        })
        view["seats"] = seats
        command = {
            "schema": core_bridge.COMMAND_SCHEMA,
            "type": "play",
            "procedure": procedure,
            "actor": actor,
            "view": view,
            "inputs": {},
            "listeners": runner.listeners,
            "break_after_pay": False,
            "facts": [fact.id for fact in engine.campaign.facts],
            "target": enemy.id,
        }
        if command_id:
            command["id"] = str(command_id)
        runner.external_roller = True
        from .procedure_play import _command_session, _rust_apply
        session = _command_session(engine, runner)
        session["facts"] = sorted(
            fact.id for fact in engine.campaign.facts if actor in (fact.known_by or [])
        )
        try:
            result = _rust_apply(
                engine, session, command, roller=engine.roller,
                hold=bool(getattr(engine, "hold_roll_pause", False)),
            )
        except Exception as exc:
            raise EngineError(str(exc)) from exc
        if result.get("status") != "completed":
            raise EngineError("Action did not resolve")
        return _settle(engine, runner, row, actor, result, core_bridge.RUST, command=command)
    finally:
        engine.procedure_doc = previous
        engine.hold_roll_pause = held_pause


def _written_pool(engine, actor: str) -> dict:
    pool = (engine.campaign.procedure_state or {}).get("pool") or {}
    held = pool.get(actor) if isinstance(pool, dict) else None
    return dict(held) if isinstance(held, dict) else {}


def _written_dice(engine, actor: str) -> list:
    dice = (engine.campaign.procedure_state or {}).get("dice") or {}
    held = dice.get(actor) if isinstance(dice, dict) else None
    return list(held) if isinstance(held, list) else []


def _last_faces(engine) -> list[int]:
    log = engine.campaign.roll_log
    if not log:
        return []
    faces = getattr(log[-1], "dice", None) or getattr(log[-1], "faces", None) or ()
    return [int(face) for face in faces]


def _roll_round(spec: dict, engine) -> dict:
    from .engine import PendingAttackError

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    if ent.data.get("pending_attack"):
        raise PendingAttackError(actor)
    tick_clock = spec.get("tick_clock", True)
    if tick_clock is not True and tick_clock is not False:
        tick_clock = True
    _require_rust(engine)
    dice = _actor_dice(engine, actor)
    _seed(engine, actor, pool={})
    _play(engine, actor, "open_pool", command_id=spec.get("command_id"))
    pool = _written_pool(engine, actor)
    drawn = _last_faces(engine)
    shown = []
    for die, value in zip(dice, drawn):
        faces = die.get("faces") or []
        if not faces:
            continue
        index = (int(value) - 1) % len(faces)
        shown.append({"die": die.get("id", "die"), "value": int(value), "face": dict(faces[index])})
    ent.data["pool"] = dict(pool)
    engine._reset_reactions(ent)
    ent.data["pool_at_roll"] = dict(pool)
    hurt = {(str(item.get("die")), int(item.get("index", -1)))
            for item in (ent.data.get("hurt_faces") or [])}
    for face_info in shown:
        if (str(face_info.get("die")), int(face_info.get("value", 0)) - 1) in hurt:
            engine.apply_damage(ent.id, 1, source=f"the {face_info.get('die')} die")
    engine.record_event("roll_round", {"actor": ent.id, "shown": shown, "pool": dict(pool)})
    rolled = {"kind": "roll_round", "actor": actor, "shown": shown, "pool": dict(pool)}
    engine._results.append(rolled)
    was_fighting = bool(engine._scene(ent).get("threat"))
    prior_round = int(engine._scene(ent).get("combat_round") or 0)
    clock = engine._advance_round(ent, tick_clock=bool(tick_clock))
    if clock:
        rolled["clock"] = clock
    scene = engine._scene(ent, create=True)
    if was_fighting and scene.get("threat"):
        scene["combat_round"] = max(1, prior_round) + 1
        rolled["combat_round"] = scene["combat_round"]
        engine.emit_clock_event("combat_round", actor=ent, place=engine.campaign.current_location)
    if scene.get("threat"):
        opened = engine._open_round_enemy_attacks(ent)
        if opened:
            if opened.get("pending_attack"):
                rolled["pending_attack"] = opened["pending_attack"]
            if opened.get("queue"):
                rolled["pending_attack_queue"] = opened["queue"]
            if opened.get("skips"):
                rolled["enemy_skips"] = opened["skips"]
    engine._save()
    out = {"ok": True, "kind": "roll_round", "actor": actor,
           "pool": pool, "shown": shown, "clock": rolled.get("clock") or ""}
    if rolled.get("combat_round"):
        out["combat_round"] = rolled["combat_round"]
    if rolled.get("pending_attack"):
        out["pending_attack"] = rolled["pending_attack"]
    if rolled.get("pending_attack_queue"):
        out["pending_attack_queue"] = rolled["pending_attack_queue"]
    if rolled.get("enemy_skips"):
        out["enemy_skips"] = rolled["enemy_skips"]
    if engine._results and engine._results[-1].get("kind") == "sanity":
        toll = engine._results[-1]
        out["sanity_from"] = toll.get("from")
        out["sanity_to"] = toll.get("to")
    return out


def _die_index(dice: list, die) -> int | None:
    if isinstance(die, int) or (isinstance(die, str) and str(die).isdigit()):
        index = int(die)
        return index if 0 <= index < len(dice) else None
    want = str(die or "").strip().lower()
    for index, row in enumerate(dice):
        if str((row or {}).get("id") or "").lower() == want:
            return index
    return None


def _spend_face(spec: dict, engine) -> dict:
    from .engine import EngineError

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    if engine.campaign.ruleset != "dicebound":
        raise EngineError("face-points belong to the dicebound ruleset")
    points = int(ent.data.get("face_points", 0) or 0)
    if points < 1:
        raise EngineError("you have no face-points to spend")
    rules = engine._rules()
    attr = canonical_attribute(spec.get("attribute"), rules)
    aligned = list(engine._aligned_dice(ent))
    count = int(rules.get("die_count") or len(aligned) or 0)
    unlocked = int(ent.data.get("dice_unlocked", count) or count)
    die_index = _die_index(aligned, spec.get("die", 0))
    if die_index is None:
        raise EngineError("no such die")
    if die_index >= unlocked:
        raise EngineError("that die is still locked")
    face_index = int(spec.get("face", 0))
    faces = list((aligned[die_index] or {}).get("faces") or [])
    if not (0 <= face_index < len(faces)):
        raise EngineError("no such face")
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    die_id = str(aligned[die_index].get("id") or "")
    for row in doc["procedures"]:
        if row.get("id") == "change_face":
            row["steps"][0]["die"] = die_id
            row["steps"][0]["index"] = face_index
            row["steps"][0]["attribute"] = attr
    _seed(engine, actor)
    _play(engine, actor, "change_face", document=doc, command_id=spec.get("command_id"))
    written = _written_dice(engine, actor)
    by_id = {str(row.get("id")): row for row in written if isinstance(row, dict)}
    restored = []
    for index, row in enumerate(aligned):
        current = dict(row)
        if index < unlocked and str(row.get("id")) in by_id:
            current["faces"] = [normalise_face(face) for face in by_id[str(row.get("id"))].get("faces") or []]
        restored.append(current)
    ent.data["dice"] = restored
    values = (engine.campaign.procedure_state or {}).get("values") or {}
    left = values.get(json.dumps([actor, "face_points"]))
    ent.data["face_points"] = int(left) if type(left) is int else points - 1
    engine._sync_proficiency(ent)
    face_now = normalise_face((restored[die_index].get("faces") or [])[face_index])
    hurt = [
        item for item in (ent.data.get("hurt_faces") or [])
        if not (str(item.get("die")) == die_id and int(item.get("index", -1)) == face_index)
    ]
    ent.data["hurt_faces"] = hurt
    out = {
        "kind": "spend_face",
        "actor": ent.id,
        "die": die_id,
        "die_index": die_index,
        "face": face_index,
        "attribute": attr,
        "face_now": dict(face_now),
        "face_points": ent.data["face_points"],
        "proficiency": dict(ent.data["proficiency"]),
    }
    engine.record_event("face_point_spent", out)
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _strike(spec: dict, engine) -> dict:
    from .engine import EngineError, PendingAttackError, UnaffordableError

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    if ent.data.get("pending_attack"):
        raise PendingAttackError(actor)
    target = spec.get("target")
    if not target:
        raise EngineError("no target")
    foe, aim_point = engine._resolve_combat_aim(ent, target)
    rules = engine._rules()
    names = [str(name) for name in (rules.get("fist_attributes") or ["Brawn", "Finesse"])]
    cost = int(rules.get("fist_cost", 1))
    pool = dict(ent.data.get("pool") or {})
    attr = str(spec.get("attribute") or "").strip()
    if attr:
        attr = attr[:1].upper() + attr[1:].lower()
    canonical = {name.lower(): name for name in names}
    if attr.lower() in canonical:
        attr = canonical[attr.lower()]
    if attr not in names:
        attr = next((name for name in names if int(pool.get(name, 0) or 0) >= cost), "")
    if not attr or int(pool.get(attr, 0) or 0) < cost:
        raise UnaffordableError(actor, "fists", "strike",
                                [" or ".join(f"{name} x{cost}" for name in names)])
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    ac = int(foe.ac or 0)
    if aim_point is not None:
        ac = max(1, ac + int(aim_point.get("ac_mod") or 0))
    to_hit = int(rules.get("fist_to_hit", 0) or 0) - engine._omen_penalty(ent)
    # Rust compares the bare face with armour. Shift the authored threshold by
    # the catalog to-hit so a non-critical face still uses d20 + to_hit >= AC.
    threshold = max(1, ac - to_hit)
    procedure = f"strike_{attr.lower()}"
    for row in doc["procedures"]:
        if row.get("id") == procedure:
            row["steps"][0]["ac"] = threshold
            row["steps"][0]["damage"] = max(1, int(rules.get("fist_damage", 1)))
            row["steps"][0]["cost"] = max(1, cost)
    _seed(engine, actor, pool=pool)
    before_wounds = int(((engine.campaign.procedure_state or {}).get("wounds") or {}).get(foe.id) or 0)
    played = _play(
        engine, actor, procedure, document=doc, target=foe.id,
        command_id=spec.get("command_id"), enemy=foe,
    )
    ent.data["pool"] = _written_pool(engine, actor)
    after_wounds = int(((engine.campaign.procedure_state or {}).get("wounds") or {}).get(foe.id) or 0)
    hit = bool(played.get("hit")) or after_wounds > before_wounds
    faces = _last_faces(engine)
    natural = faces[0] if faces else 0
    damage = 0
    glancing = False
    mark_hit = {}
    if hit:
        damage = int(rules.get("fist_damage", 1))
        scaled = engine._scale_body_shot(foe, damage, aim_point)
        glancing = bool(aim_point is None and scaled != damage)
        damage = scaled
        engine.apply_damage(foe.id, damage, source=f"{ent.name}'s fist")
        mark_hit = engine._apply_mark_on_hit(ent, foe, aim_point)
    if foe.alive():
        engine._ensure_fight(ent)
    clock = engine._advance_round(ent)
    payload = {"actor": ent.id, "target": foe.id, "attribute": attr,
               "cost": {attr: cost}, "d20": natural, "ac": ac, "hit": hit,
               "critical": False, "damage": damage}
    if aim_point is not None:
        payload["weak_point"] = str(aim_point.get("id") or aim_point.get("name") or "")
    if glancing:
        payload["glancing"] = True
    if mark_hit:
        payload["mark_effect"] = mark_hit
    if clock:
        payload["clock"] = clock
    engine.record_event("strike", payload)
    out = {"kind": "strike", **payload}
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}
