"""Dicebound catalogue pin and the seated Rust route for new campaigns.

A new Dicebound table keeps its check pin and also stores the procedure
document that opens the pool, edits a face, studies, recalls, readies a
hand, strikes, reacts, counts the dock clock, charges a hurt face, and
stages or lands an enemy blow. A save whose runtime has no ``dicebound``
pin stays on the catalog engine. Python does not decide those verbs once
that pin is present.
"""
from __future__ import annotations

import json
import re
from copy import deepcopy

from .dice import canonical_attribute, normalise_face
from .procedures import construct, document


REVISION = "dicebound-routes-2"
OWNED = (
    "roll_round", "spend_face", "strike", "study", "recall", "equip",
    "react", "resolve",
)
_DAMAGE = re.compile(r"^\s*(\d*)d(\d+)([+-]\d+)?\s*$", re.IGNORECASE)


def catalog_document(profile: dict | None = None) -> dict:
    """The authored Dicebound decisions for one book."""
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
        {"id": "vision", "label": "Vision", "min": 0, "max": 99,
         "initial": 0, "owner": "personal"},
        {"id": "insight", "label": "Insight", "min": 0, "max": 99,
         "initial": 0, "owner": "personal"},
        {"id": "sigil", "label": "Sigil", "min": 0, "max": 1, "initial": 0, "owner": "personal"},
        {"id": "recalled", "label": "Recalled", "min": 0, "max": 1, "initial": 0, "owner": "personal"},
        {"id": "hp", "label": "Hit points", "min": 0, "max": 99, "initial": 1, "owner": "personal"},
        {"id": "shown_hurt", "label": "Hurt faces shown", "min": 0, "max": 9,
         "initial": 0, "owner": "personal"},
        {"id": "brawn", "label": "Brawn", "min": 0, "max": 99, "initial": 0, "owner": "personal"},
        {"id": "finesse", "label": "Finesse", "min": 0, "max": 99, "initial": 0, "owner": "personal"},
        {"id": "delay", "label": "Delay", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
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
    procedures.extend(_study_recall_equip_react())
    procedures.extend(_clock_hurt_blow())
    return document(
        procedures,
        revision=REVISION,
        resources=resources,
        tracks=[{"id": "counted_round", "label": "Counted round", "min": 0, "max": 99, "initial": 0}],
        zones=[
            {"id": "pack", "owner": "personal", "initial": []},
            {"id": "hand", "owner": "personal", "initial": []},
        ],
        dice=dice,
        values=[
            {"id": "target", "label": "Difficulty", "type": "number", "initial": 12},
            {"id": "total", "label": "Blow", "type": "number", "initial": 0},
            {"id": "bonus", "label": "Damage bonus", "type": "number", "initial": 0},
        ],
        cards=[{"id": "lantern", "label": "Lantern"}],
    )


def _check_steps(cost_resource: str) -> list:
    return [
        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
        {"op": "set", "name": "total", "type": "number", "value": {
            "calc": "add", "of": [
                {"read": "die", "reading": "sum"},
                {"ref": "resource.proficiency"},
            ],
        }},
        {"op": "compare", "as": "margin", "left": {"ref": "total"},
         "right": {"ref": "value.target"}},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
    ]


def _study_recall_equip_react() -> list:
    study = construct(
        "study_mark", "Study the mark",
        _check_steps("vision") + [
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "sigil", "amount": {"lit": 1}},
                {"op": "adjust", "resource": "face_points", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "sigil", "type": "number", "value": {"ref": "resource.sigil"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "sigil", "type": "number"},
        ],
        cost=[{"resource": "vision", "amount": 1}],
        available={"calc": "eq", "of": [{"ref": "resource.sigil"}, {"lit": 0}]},
    )
    recall = construct(
        "recall_mark", "Recall the mark",
        [
            {"op": "adjust", "resource": "recalled", "amount": {"lit": 1}},
        ],
        cost=[{"resource": "insight", "amount": 1}],
        available={"all": [
            {"calc": "eq", "of": [{"ref": "resource.sigil"}, {"lit": 1}]},
            {"calc": "eq", "of": [{"ref": "resource.recalled"}, {"lit": 0}]},
        ]},
    )
    equip = construct(
        "equip", "Equip",
        [
            {"op": "move", "card": "lantern", "from": "pack", "to": "hand"},
            {"op": "adjust", "resource": "delay", "amount": {"lit": 1}},
        ],
    )
    react = construct(
        "react", "React",
        _check_steps("brawn") + [
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
        ],
        cost=[{"resource": "brawn", "amount": 1}],
    )
    for row in (study, recall, equip, react):
        row["player_action"] = True
    return [study, recall, equip, react]


def _clock_hurt_blow() -> list:
    clock = construct(
        "count_round", "Count the round",
        [{"op": "advance", "track": "counted_round", "amount": 1}],
    )
    hurt = construct(
        "hurt_shown", "Hurt face",
        [{"op": "adjust", "resource": "hp", "amount": {
            "calc": "sub", "of": [{"lit": 0}, {"ref": "resource.shown_hurt"}],
        }}],
        available={"calc": "gte", "of": [{"ref": "resource.shown_hurt"}, {"lit": 1}]},
    )
    stage = construct(
        "stage_blow", "Stage the blow",
        [
            {"op": "roll", "as": "blow", "count": {"lit": 1}, "sides": 20, "mode": "highest"},
            {"op": "set", "name": "face", "type": "number",
             "value": {"read": "blow", "reading": "highest"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "face", "type": "number"}],
    )
    choose = construct(
        "choose_attack", "Choose the attack",
        [
            {"op": "roll", "as": "choice", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "face", "type": "number",
             "value": {"read": "choice", "reading": "sum"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "face", "type": "number"}],
    )
    land = construct(
        "land_blow", "Land the blow",
        [
            {"op": "compare", "as": "margin", "left": {"ref": "value.total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "roll", "as": "damage", "count": {"lit": 1}, "sides": 4, "mode": "sum"},
                {"op": "set", "name": "hurt", "type": "number", "value": {
                    "calc": "add", "of": [
                        {"read": "damage", "reading": "sum"},
                        {"ref": "value.bonus"},
                    ],
                }},
            ], "else": [
                {"op": "set", "name": "hurt", "type": "number", "value": {"lit": 0}},
            ]},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "hurt", "type": "number"},
        ],
    )
    for row in (clock, hurt, stage, choose, land):
        row["player_action"] = True
    return [clock, hurt, stage, choose, land]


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
    # Catalog verbs refuse a noncombat action while a foe is on the actor.
    # The seated route has to keep that lock, or study and recall slip through.
    engine._require_phase(spec.get("actor", "pc"), kind)
    if kind == "roll_round":
        return _roll_round(spec, engine)
    if kind == "spend_face":
        return _spend_face(spec, engine)
    if kind == "strike":
        return _strike(spec, engine)
    if kind == "study":
        return _study(spec, engine)
    if kind == "recall":
        return _recall(spec, engine)
    if kind == "equip":
        return _equip(spec, engine)
    if kind == "react":
        return _react(spec, engine)
    return _resolve(spec, engine)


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


def _key(actor: str, name: str) -> str:
    return json.dumps([actor, name])


def _track_key(name: str) -> str:
    return json.dumps(["track", name])


def _read_value(engine, key: str, default: int = 0) -> int:
    values = (engine.campaign.procedure_state or {}).get("values") or {}
    held = values.get(key)
    return int(held) if type(held) is int else default


def _pool_attr(pool: dict, name: str) -> int:
    return int((pool or {}).get(name, 0) or 0)


def _seed(engine, actor: str, *, pool: dict | None = None, extra: dict | None = None,
          zones: dict | None = None) -> None:
    ent = engine._resolve(actor)
    state = dict(engine.campaign.procedure_state or {})
    dice = dict(state.get("dice") or {})
    dice[actor] = _actor_dice(engine, actor)
    state["dice"] = dice
    pools = dict(state.get("pool") or {})
    held_pool = dict(pool if pool is not None else (ent.data.get("pool") or {}))
    pools[actor] = held_pool
    state["pool"] = pools
    values = dict(state.get("values") or {})
    values[_key(actor, "face_points")] = int(ent.data.get("face_points") or 0)
    proficiency = ent.data.get("proficiency") or {}
    total = sum(int(proficiency.get(name) or 0) for name in proficiency) if isinstance(proficiency, dict) else 0
    values[_key(actor, "proficiency")] = total
    values[_key(actor, "vision")] = _pool_attr(held_pool, "Vision")
    values[_key(actor, "insight")] = _pool_attr(held_pool, "Insight")
    values[_key(actor, "brawn")] = _pool_attr(held_pool, "Brawn")
    values[_key(actor, "finesse")] = _pool_attr(held_pool, "Finesse")
    values[_key(actor, "hp")] = int(ent.hp or 0)
    scene = engine._scene(ent) or {}
    values[_key(actor, "sigil")] = 1 if "barrel" in [str(i) for i in (scene.get("marks_seen") or [])] else 0
    values[_key(actor, "recalled")] = 1 if "barrel" in [str(i) for i in (scene.get("marks_recalled") or [])] else 0
    values[_track_key("counted_round")] = int(scene.get("clock_round") or 0)
    if extra:
        for name, amount in extra.items():
            if name.startswith("track:"):
                values[_track_key(name.split(":", 1)[1])] = int(amount)
            elif name.startswith("value:"):
                continue
            else:
                values[_key(actor, name)] = int(amount)
    state["values"] = values
    if zones is not None:
        state["zones"] = dict(zones)
    engine.campaign.procedure_state = state


def _patch_target(doc: dict, target: int) -> dict:
    values = list(doc.get("values") or [])
    found = False
    for row in values:
        if isinstance(row, dict) and row.get("id") == "target":
            row["initial"] = int(target)
            found = True
    if not found:
        values.append({"id": "target", "label": "Difficulty", "type": "number", "initial": int(target)})
    doc["values"] = values
    return doc


def _play(engine, actor: str, procedure: str, *, document: dict | None = None,
          target: str | None = None, command_id=None, enemy=None) -> dict:
    from .engine import EngineError
    from .procedure_play import TableRunner, _offer_view, _play_rust, _settle
    from . import core_bridge

    held = pinned(engine)
    previous = engine.procedure_doc
    held_pause = bool(getattr(engine, "hold_roll_pause", False))
    # These catalog verbs already finish inside the action. Draw now so the
    # writeback can use the receipt.
    engine.hold_roll_pause = False
    engine.procedure_doc = document or held["document"]
    try:
        runner = TableRunner(engine)
        row = runner.procedures.get(procedure)
        if row is None:
            raise EngineError("This campaign pin has no " + procedure)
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


def _spend_pool(ent, cost: dict) -> None:
    pool = dict(ent.data.get("pool") or {})
    for attr, amount in cost.items():
        left = int(pool.get(attr, 0) or 0) - int(amount)
        if left <= 0:
            pool.pop(attr, None)
        else:
            pool[attr] = left
    ent.data["pool"] = pool


def _shown_from_pool(engine, actor: str, dice: list) -> list:
    drawn = _last_faces(engine)
    shown = []
    for die, value in zip(dice, drawn):
        faces = die.get("faces") or []
        if not faces:
            continue
        index = (int(value) - 1) % len(faces)
        shown.append({"die": die.get("id", "die"), "value": int(value), "face": dict(faces[index])})
    return shown


def _hurt_count(ent, shown: list) -> int:
    hurt = {(str(item.get("die")), int(item.get("index", -1)))
            for item in (ent.data.get("hurt_faces") or [])}
    count = 0
    for face_info in shown:
        if (str(face_info.get("die")), int(face_info.get("value", 0)) - 1) in hurt:
            count += 1
    return count


def _count_clock(engine, actor: str, tick_clock: bool) -> str:
    ent = engine._resolve(actor)
    ent.data["round_token"] = int(ent.data.get("round_token", 0) or 0) + 1
    ent.data.pop("chase_left", None)
    ent.data.pop("chase_round", None)
    engine._tick_environment(ent)
    if not tick_clock:
        return ""
    _seed(engine, actor)
    _play(engine, actor, "count_round")
    counted = _read_value(engine, _track_key("counted_round"), 0)
    scene = engine._scene(ent, create=True)
    scene["clock_round"] = counted
    # Authored beats, captain delay, and world clocks still apply from the
    # counted round. The count itself is the Rust track.
    return engine._tick_clock(ent)


def _stage_face(engine, actor: str, foe, command_id=None) -> tuple[int, list[int]]:
    from .rulings import die_kind

    held = pinned(engine)
    doc = deepcopy(held["document"])
    tier = str(foe.data.get("tier") or "").strip().lower()
    boss = tier == "boss"
    look = die_kind(engine._rules(), "boss" if boss else "enemy")
    sides = max(2, int(look.get("sides") or 20))
    count = 2 if boss else max(1, int(look.get("count") or 1))
    keep = "highest" if boss else str(look.get("keep") or "all").lower()
    mode = "highest" if keep == "highest" or count > 1 else (
        "lowest" if keep == "lowest" else "sum"
    )
    reading = "highest" if mode == "highest" else ("lowest" if mode == "lowest" else "sum")
    for row in doc["procedures"]:
        if row.get("id") == "stage_blow":
            row["steps"][0]["sides"] = sides
            row["steps"][0]["count"] = {"lit": count}
            row["steps"][0]["mode"] = mode
            row["steps"][1]["value"] = {"read": "blow", "reading": reading}
    _seed(engine, actor)
    _play(engine, actor, "stage_blow", document=doc, command_id=command_id)
    faces = _last_faces(engine)
    if not faces:
        return 0, []
    if mode == "highest":
        natural = max(faces)
    elif mode == "lowest":
        natural = min(faces)
    else:
        natural = faces[0]
    return natural, faces


def _choice_face(engine, actor: str, sides: int) -> int:
    held = pinned(engine)
    doc = deepcopy(held["document"])
    for row in doc["procedures"]:
        if row.get("id") == "choose_attack":
            row["steps"][0]["sides"] = max(2, int(sides))
    _seed(engine, actor)
    _play(engine, actor, "choose_attack", document=doc)
    faces = _last_faces(engine)
    return faces[0] if faces else 0


def _pending_from_face(engine, actor_ent, foe, natural: int, faces: list[int] | None = None) -> dict:
    from .engine import attack_hits
    from .rulings import die_kind
    from .state import new_id

    to_hit = int(foe.data.get("to_hit", 0) or 0)
    tier = str(foe.data.get("tier") or "").strip().lower()
    boss = tier == "boss"
    look = die_kind(engine._rules(), "boss" if boss else "enemy")
    ac = int(actor_ent.data.get("ac", 10) or 10)
    damage = foe.data.get("damage")
    attack_name = ""
    attack_line = ""
    attack_extra: dict = {}
    attack_id = None
    attack_pick = None
    chosen = None
    attacks = foe.data.get("attacks")
    if isinstance(attacks, list) and attacks:
        from . import attacks as attacks_mod
        rule = foe.data.get("attack_choice")
        sides = attacks_mod.choice_sides(foe.data) if isinstance(rule, dict) else None
        if sides is None:
            first = next((a for a in attacks if isinstance(a, dict)), None)
            chosen = (first, None) if len(attacks) == 1 and first else None
        else:
            face = _choice_face(engine, actor_ent.id, sides)
            picked = attacks_mod.pick(foe.data, face)
            if picked is not None:
                attack, row_index = picked
                row = rule["table"][row_index]
                span = attacks_mod.parse_range(row.get("range")) or (face, face)
                chosen = attack, {
                    "die": attacks_mod.die_label(sides),
                    "sides": sides,
                    "face": face,
                    "dice": [face],
                    "row": row_index,
                    "range": [span[0], span[1]],
                }
    if chosen is not None:
        attack, attack_pick = chosen
        attack_id = str(attack.get("id") or "") or None
        if attack.get("damage"):
            damage = attack.get("damage")
        attack_name = str(attack.get("name") or attack_id or "").strip()
        attack_line = str(attack.get("line") or "").strip()
        if attack.get("sanity") is not None:
            attack_extra["sanity"] = int(attack.get("sanity") or 0)
    pending = {
        "id": new_id("atk"),
        "attacker": foe.id,
        "attacker_name": foe.name,
        "target": actor_ent.id,
        "d20": natural,
        "dice": list(faces or [natural]),
        "tier": tier or None,
        "die": "boss" if boss else "enemy",
        "die_label": str(look.get("label") or ("Boss Die" if boss else "Enemy Die")),
        "to_hit": to_hit,
        "total": natural + to_hit,
        "table_total": None,
        "ac": ac,
        "defence": 0,
        "effective_ac": ac,
        "would_hit": attack_hits(natural, to_hit, ac),
        "used": [],
        "damage": damage,
        "attack_id": attack_id,
        "attack_name": attack_name or None,
        "attack_line": attack_line or None,
        "attack_extra": attack_extra or None,
        "attack_choice": attack_pick,
        "reactions": [dict(r) for r in (actor_ent.data.get("reactions") or [])],
    }
    engine._ensure_fight(actor_ent)
    actor_ent.data["pending_attack"] = pending
    if actor_ent.kind == "pc":
        engine._note_enemy_attack(actor_ent, foe)
    engine.record_event("attack_pending", {"actor": actor_ent.id, **pending})
    return pending


def _open_enemy_blows(engine, actor_ent) -> dict | None:
    if engine.campaign.ruleset != "dicebound":
        return None
    scene = engine._scene(actor_ent)
    if not scene.get("threat"):
        return None
    hold = int(scene.get("attack_from_round") or 0)
    token = int(actor_ent.data.get("round_token", 0) or 0)
    if hold and token < hold:
        return None
    if actor_ent.data.get("pending_attack"):
        return None
    if actor_ent.kind == "pc":
        engine._journal_see_enemies_here(actor_ent)
    foes = engine._living_foes_here(actor_ent)
    skips: list = []
    attackers: list = []
    for foe in foes:
        reason = engine._enemy_attack_skip_reason(foe)
        if reason:
            skip = {"attacker": foe.id, "attacker_name": foe.name, "reason": reason}
            skips.append(skip)
            engine.record_event("enemy_skip", {"actor": actor_ent.id, **skip})
        else:
            attackers.append(foe)
    for foe in foes:
        engine._tick_enemy_statuses(foe)
    if not attackers:
        actor_ent.data.pop("pending_attack_queue", None)
        return {"pending_attack": None, "queue": [], "skips": skips}
    first, rest = attackers[0], attackers[1:]
    actor_ent.data["pending_attack_queue"] = [f.id for f in rest]
    face, drawn = _stage_face(engine, actor_ent.id, first)
    pending = _pending_from_face(engine, actor_ent, first, face, drawn)
    return {
        "pending_attack": pending,
        "queue": list(actor_ent.data.get("pending_attack_queue") or []),
        "skips": skips,
    }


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
    shown = _shown_from_pool(engine, actor, dice)
    ent.data["pool"] = dict(pool)
    engine._reset_reactions(ent)
    ent.data["pool_at_roll"] = dict(pool)
    hurt_n = _hurt_count(ent, shown)
    if hurt_n:
        _seed(engine, actor, extra={"shown_hurt": hurt_n, "hp": int(ent.hp or 0)})
        before = int(ent.hp or 0)
        _play(engine, actor, "hurt_shown")
        after = _read_value(engine, _key(actor, "hp"), before)
        lost = max(0, before - after)
        if lost:
            engine.apply_damage(ent.id, lost, source=f"the hurt face")
    engine.record_event("roll_round", {"actor": ent.id, "shown": shown, "pool": dict(pool)})
    rolled = {"kind": "roll_round", "actor": actor, "shown": shown, "pool": dict(pool)}
    engine._results.append(rolled)
    was_fighting = bool(engine._scene(ent).get("threat"))
    prior_round = int(engine._scene(ent).get("combat_round") or 0)
    clock = _count_clock(engine, actor, bool(tick_clock))
    if clock:
        rolled["clock"] = clock
    scene = engine._scene(ent, create=True)
    if was_fighting and scene.get("threat"):
        scene["combat_round"] = max(1, prior_round) + 1
        rolled["combat_round"] = scene["combat_round"]
        engine.emit_clock_event("combat_round", actor=ent, place=engine.campaign.current_location)
    if scene.get("threat"):
        opened = _open_enemy_blows(engine, ent)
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
    left = _read_value(engine, _key(actor, "face_points"), points - 1)
    ent.data["face_points"] = left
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
    clock = _count_clock(engine, actor, True)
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


def _mark_feature(engine, feature: str):
    from .engine import EngineError

    match = engine._match_feature(feature)
    if match is None:
        raise EngineError("there is no such place")
    return match


def _study(spec: dict, engine) -> dict:
    from .engine import EngineError, UnaffordableError, affordability_gaps

    actor = spec.get("actor", "pc")
    feature = spec.get("feature", "barrel")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    scene = engine._scene(ent, create=True)
    match = _mark_feature(engine, feature)
    fid = str(match.get("id") or "")
    seen = {str(i) for i in (scene.get("features") or [])}
    if fid not in seen:
        raise EngineError("you have not made that out")
    mark = match.get("mark") if isinstance(match.get("mark"), dict) else None
    if not mark:
        raise EngineError("there is no mark to study")
    known = [str(i) for i in (scene.get("marks_seen") or [])]
    seen_line = str((mark.get("prose") or {}).get("seen") or "").strip() or (
        "The mark is cut into the wax. The lid stays sealed.")
    if fid in known:
        note = seen_line
        payload = {"actor": ent.id, "feature": fid, "note": note,
                   "revealed": True, "already": True}
        engine.record_fact("character", note, [ent.id])
        engine.record_event("study", payload)
        out = {"kind": "study", **payload}
        engine._results.append(out)
        engine._save()
        return {"ok": True, **out}
    cost = {str(k): int(v) for k, v in (mark.get("cost") or {"Vision": 1}).items()}
    pool = dict(ent.data.get("pool") or {})
    missing = affordability_gaps(pool, cost)
    if missing:
        raise UnaffordableError(ent.id, fid or "the mark", "study", missing)
    check = mark.get("check") if isinstance(mark.get("check"), dict) else {
        "ability": "Vision", "dc": 12, "tag": "perception", "partial": 3,
    }
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    built = engine._build_gate(ent, None, check, cost)
    prof = int(built.proficiency)
    dc = int(built.effective_dc) + engine._omen_penalty(ent)
    _patch_target(doc, dc)
    for row in doc["procedures"]:
        if row.get("id") == "study_mark":
            row["cost"] = [{"resource": "vision", "amount": max(1, int(cost.get("Vision") or 1))}]
    _seed(engine, actor, extra={"proficiency": prof, "vision": _pool_attr(pool, "Vision"),
                                "sigil": 0})
    played = _play(engine, actor, "study_mark", document=doc, command_id=spec.get("command_id"))
    _spend_pool(ent, cost)
    natural = int(played.get("roll") or (_last_faces(engine) or [0])[0])
    total = natural + prof
    revealed = bool(played.get("hit")) or total >= dc or natural == 20 or total >= 20
    miss_line = str((mark.get("prose") or {}).get("miss") or "").strip() or (
        "Whatever is scored there will not resolve.")
    if revealed:
        known.append(fid)
        scene["marks_seen"] = known
        note = seen_line
        ent.data["face_points"] = _read_value(
            engine, _key(actor, "face_points"), int(ent.data.get("face_points") or 0) + 1)
    else:
        note = miss_line
    engine.record_fact("character", note, [ent.id])
    payload = {"actor": ent.id, "feature": fid, "note": note,
               "revealed": revealed, "cost": cost,
               "result": ("crit" if revealed and (natural == 20 or total >= 20) else
                   "success" if revealed else "fail")}
    engine.record_event("study", payload)
    out = {"kind": "study", **payload}
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _recall(spec: dict, engine) -> dict:
    from .engine import EngineError, UnaffordableError

    actor = spec.get("actor", "pc")
    feature = spec.get("feature", "barrel")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    scene = engine._scene(ent, create=True)
    match = _mark_feature(engine, feature)
    fid = str(match.get("id") or "")
    known = [str(i) for i in (scene.get("marks_seen") or [])]
    if fid not in known:
        raise EngineError("you have not made the mark out")
    recalled = [str(i) for i in (scene.get("marks_recalled") or [])]
    if fid in recalled:
        note = "You already wrote down where you had seen that mark."
        payload = {"actor": ent.id, "feature": fid, "note": note, "already": True}
        engine.record_fact("character", note, [ent.id])
        engine.record_event("recall", payload)
        out = {"kind": "recall", **payload}
        engine._results.append(out)
        engine._save()
        return {"ok": True, **out}
    pool = dict(ent.data.get("pool") or {})
    if int(pool.get("Insight", 0) or 0) < 1:
        raise UnaffordableError(ent.id, fid or "the mark", "recall", ["Insight"])
    _require_rust(engine)
    _seed(engine, actor, extra={"insight": _pool_attr(pool, "Insight"), "sigil": 1, "recalled": 0})
    _play(engine, actor, "recall_mark", command_id=spec.get("command_id"))
    _spend_pool(ent, {"Insight": 1})
    unlocked = engine._unlock_journal(ent, on="recall", feature=fid)
    book = engine._journal_by_id(ent)
    note = ""
    for eid in unlocked:
        text = str((book.get(eid) or {}).get("text") or "").strip()
        if text:
            note = text
            break
    if not note:
        note = ("I have seen that mark before — in the margins of cases "
                "that never made the papers.")
    recalled.append(fid)
    scene["marks_recalled"] = recalled
    engine.record_fact("character", note, [ent.id])
    payload = {"actor": ent.id, "feature": fid, "note": note,
               "unlocked": unlocked, "cost": {"Insight": 1}}
    engine.record_event("recall", payload)
    out = {"kind": "recall", **payload}
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _card_id(card) -> str:
    if isinstance(card, dict):
        return str(card.get("id") or "")
    return str(card or "")


def _pack_ids(engine, ent) -> list[str]:
    held = []
    for card in ent.inventory or []:
        item_id = _card_id(card)
        if item_id:
            held.append(item_id)
    return held


def _equip(spec: dict, engine) -> dict:
    from .engine import EngineError, ItemNotFoundError, PendingAttackError

    actor = spec.get("actor", "pc")
    item = spec.get("item")
    replace = spec.get("replace")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    if ent.data.get("pending_attack"):
        raise PendingAttackError(actor)
    card = engine._find_item(ent, item)
    if card is None:
        raise ItemNotFoundError(actor, item)
    item_id = str(card.get("id") if isinstance(card, dict) else card)
    wield = card if isinstance(card, dict) else {"id": item_id}
    if not engine._wieldable_card(wield):
        raise EngineError(f"{item!r} is not something you can ready into a hand")
    hands = engine._hands(ent)
    if item_id in hands:
        raise EngineError(f"{item!r} is already in hand")
    ready = dict(ent.data.get("hand_ready") or {})
    replaced = None
    locked_slots = sum(int(a.get("slots") or 0) for a in engine._ailments(ent))
    slots = int(engine._rules().get("hand_slots", 2)) - locked_slots
    if len(hands) >= slots:
        if not replace:
            raise EngineError("both hands are full; name the item to swap out")
        old = engine._find_item(ent, replace)
        old_id = str(old.get("id") if isinstance(old, dict) else old) if old else ""
        if old_id not in hands:
            raise EngineError(f"{replace!r} is not in hand")
        hands.remove(old_id)
        ready.pop(old_id, None)
        replaced = old_id
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    pack = [cid for cid in _pack_ids(engine, ent) if cid not in hands]
    if item_id not in pack:
        pack.append(item_id)
    cards = [{"id": cid, "label": cid} for cid in sorted(set(pack + hands + [item_id]))]
    doc["cards"] = cards
    for row in doc["procedures"]:
        if row.get("id") == "equip":
            row["steps"][0]["card"] = item_id
    zones = {
        f"{actor}/pack": list(pack),
        f"{actor}/hand": list(hands),
    }
    _seed(engine, actor, extra={"delay": 0}, zones=zones)
    _play(engine, actor, "equip", document=doc, command_id=spec.get("command_id"))
    written = (engine.campaign.procedure_state or {}).get("zones") or {}
    held_now = [str(cid) for cid in (written.get(f"{actor}/hand") or written.get("hand") or [])]
    if item_id not in held_now:
        held_now = list(hands) + [item_id]
    hands = held_now
    round_token = int(ent.data.get("round_token", 0) or 0)
    ready[item_id] = round_token + int(engine._rules().get("ready_after_rounds", 1))
    ent.data["hands"] = hands
    ent.data["hand_ready"] = ready
    payload = {"actor": ent.id, "item": item_id, "replaced": replaced,
               "round": round_token, "ready_at": ready[item_id]}
    engine.record_event("equip", payload)
    out = {"kind": "equip", **payload}
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _react_cost_resource(cost: dict) -> tuple[str, int, str]:
    if not cost:
        return "", 0, ""
    if len(cost) == 1:
        attr, amount = next(iter(cost.items()))
        return str(attr), int(amount), str(attr).lower()
    attr = next(iter(cost), "Brawn")
    return str(attr), int(cost.get(attr) or 1), str(attr).lower()


def _react(spec: dict, engine) -> dict:
    from .engine import (
        EngineError, NoPendingAttackError, ReactionError, UnaffordableError,
        attack_hits, affordability_gaps,
    )

    actor = spec.get("actor", "pc")
    reaction_id = str(spec.get("reaction") or "")
    ent = engine._resolve(actor)
    pending = ent.data.get("pending_attack")
    if not pending:
        raise NoPendingAttackError(actor)
    engine._require_reaction(ent, actor, pending)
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
    _require_rust(engine)
    attr, amount, resource = _react_cost_resource(cost)
    authored = reaction.get("check") if isinstance(reaction.get("check"), dict) else {}
    ability = str(authored.get("ability") or "").strip()
    if not ability:
        named = [
            canonical_attribute(str(key), engine._rules())
            for key in cost if str(key).strip()
        ]
        if len(named) == 1:
            ability = named[0]
        else:
            ability = {
                "block": "Brawn", "dodge": "Finesse", "cover": "Vision",
            }.get(str(reaction.get("id") or "").strip().lower(), "")
    if authored.get("dc") is not None:
        dc = int(authored.get("dc") or 0)
    else:
        dc = int(pending.get("total") or (
            int(pending["d20"]) + int(pending.get("to_hit") or 0)))
    check = dict(authored)
    check["ability"] = ability
    check["dc"] = dc
    excess = 0 if ability else int(reaction.get("defence") or 0)
    built = engine._build_gate(ent, pending.get("attacker"), check, cost, excess=excess)
    prof = int(built.proficiency) + int(built.excess)
    dc = int(built.effective_dc) + engine._omen_penalty(ent)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    _patch_target(doc, dc)
    pay = resource if resource in {"brawn", "finesse", "vision", "insight"} else "brawn"
    for row in doc["procedures"]:
        if row.get("id") == "react":
            if amount < 1 or not cost:
                row.pop("cost", None)
            else:
                row["cost"] = [{"resource": pay, "amount": max(1, amount)}]
    extra = {"proficiency": prof}
    if cost:
        extra[pay] = _pool_attr(pool, attr)
    _seed(engine, actor, extra=extra)
    played = _play(engine, actor, "react", document=doc, command_id=spec.get("command_id"))
    _spend_pool(ent, cost)
    used.append(reaction_id)
    pending["used"] = used
    ent.data["reactions_used"] = int(ent.data.get("reactions_used") or 0) + 1
    name = str(reaction.get("name") or reaction_id)
    enemy_face = int(pending["d20"])
    natural = int(played.get("roll") or (_last_faces(engine) or [0])[0])
    total = natural + prof
    success = bool(played.get("hit")) or total >= dc or natural == 20 or total >= 20
    crit, fumble, _mult = engine._hit_bounds()
    applied = 0
    if success:
        applied = int(reaction.get("defence", 0) or 0)
        pending["defence"] = int(pending.get("defence", 0)) + applied
        pending["effective_ac"] = int(pending.get("ac", 10)) + pending["defence"]
        pending["would_hit"] = attack_hits(
            enemy_face, pending["to_hit"], pending["effective_ac"],
            crit=crit, fumble=fumble)
    pending["d20"] = enemy_face
    slipped = success and not pending.get("would_hit")
    if success and slipped:
        band = f"{name} holds. You slip the blow."
    elif success:
        band = f"{name} holds. Armour {pending.get('effective_ac')}, and the blow still lands."
    else:
        band = engine._reaction_failed_line(name)
        pending["hit_lands"] = True
        pending["would_hit"] = True
        pending["hit_text"] = band
    ent.data["reaction_last"] = {
        "reaction": reaction_id, "name": name, "success": bool(success),
        "attack": pending.get("id"), "text": band,
    }
    counter = {
        "reaction": reaction_id,
        "name": name,
        "d20": int(natural),
        "dice": [int(natural)],
        "proficiency": prof,
        "total": total,
        "dc": dc,
        "success": success,
        "applied": bool(success),
        "defence": applied,
        "slipped": slipped,
        "die": "player",
        "cost": cost,
        "note": band,
        "text": band,
        "blow_lands": not success,
    }
    pending["last_counter"] = counter
    ent.data["pending_attack"] = pending
    engine.record_event("reaction", {
        "actor": ent.id, "reaction": reaction_id, "cost": cost,
        "success": success, "d20": int(natural), "total": total, "dc": dc,
        "defence": pending["defence"], "effective_ac": pending["effective_ac"],
        "would_hit": pending["would_hit"],
    })
    engine._results.append({
        "kind": "react", "reaction": reaction_id, "counter": counter,
        "pending_attack": pending,
    })
    engine._save()
    out = {"ok": True, "kind": "react", "reaction": reaction_id,
           "pending_attack": pending, "counter": counter}
    if not success and engine.failed_counter_resolves():
        landed = _resolve({"actor": actor, "type": "resolve"}, engine)
        out["resolved"] = True
        out["pending_attack"] = None
        out["resolution"] = landed
        out["auto_resolved"] = True
    return out


def _damage_draw(formula) -> tuple[int, int, int]:
    if formula is None:
        return 0, 0, 0
    if isinstance(formula, (int, float)):
        return 0, 0, int(formula)
    text = str(formula).strip()
    if text.isdigit():
        return 0, 0, int(text)
    match = _DAMAGE.match(text)
    if not match:
        return 1, 4, 0
    count = int(match.group(1) or 1)
    sides = int(match.group(2))
    bonus = int(match.group(3) or 0)
    return count, sides, bonus


def _resolve(spec: dict, engine) -> dict:
    from .engine import NoPendingAttackError, attack_hits

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    pending = ent.data.get("pending_attack")
    if not pending:
        raise NoPendingAttackError(actor)
    _require_rust(engine)
    natural = int(pending["d20"])
    to_hit = int(pending["to_hit"])
    ac = int(pending.get("effective_ac", pending.get("ac", 10)))
    crit, fumble, mult = engine._hit_bounds()
    total = natural + to_hit
    held = pinned(engine)
    doc = deepcopy(held["document"])
    count, sides, bonus = _damage_draw(pending.get("damage"))
    values = list(doc.get("values") or [])
    values = [row for row in values if not (isinstance(row, dict) and row.get("id") in {"total", "bonus"})]
    values.extend([
        {"id": "total", "label": "Blow", "type": "number", "initial": total if not pending.get("hit_lands") else max(total, ac)},
        {"id": "bonus", "label": "Damage bonus", "type": "number", "initial": bonus},
    ])
    doc["values"] = values
    _patch_target(doc, ac)
    for row in doc["procedures"]:
        if row.get("id") == "land_blow":
            if count <= 0:
                row["steps"] = [
                    {"op": "compare", "as": "margin", "left": {"ref": "value.total"},
                     "right": {"ref": "value.target"}},
                    {"op": "set", "name": "success", "type": "boolean", "value": {
                        "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
                    }},
                    {"op": "branch", "when": {"ref": "success"}, "then": [
                        {"op": "set", "name": "hurt", "type": "number",
                         "value": {"lit": max(0, bonus)}},
                    ], "else": [
                        {"op": "set", "name": "hurt", "type": "number", "value": {"lit": 0}},
                    ]},
                    {"op": "commit"},
                ]
            else:
                row["steps"][2]["then"][0]["count"] = {"lit": max(1, count)}
                row["steps"][2]["then"][0]["sides"] = max(2, sides)
    if pending.get("hit_lands"):
        # A failed counter already decided the blow lands.
        for row in doc["procedures"]:
            if row.get("id") == "land_blow":
                row["steps"][2]["when"] = {"lit": True, "type": "boolean"}
                row["steps"][2].pop("else", None)
    _seed(engine, actor)
    played = _play(engine, actor, "land_blow", document=doc, command_id=spec.get("command_id"))
    hit = bool(pending.get("hit_lands")) or bool(played.get("hit")) or attack_hits(
        natural, to_hit, ac, crit=crit, fumble=fumble)
    damage = 0
    damage_dice: list = []
    if hit:
        faces = _last_faces(engine)
        if count > 0:
            damage_dice = faces[-count:] if faces else []
            damage = sum(damage_dice) + bonus
        else:
            damage = max(0, bonus)
        if natural == crit:
            damage *= mult
        if damage:
            source = pending.get("attack_name") or f"{pending['attacker_name']}'s attack"
            engine.apply_damage(ent.id, damage, source=str(source))
        extra = pending.get("attack_extra") or {}
        if isinstance(extra, dict) and extra.get("sanity"):
            engine._apply_sanity(ent, int(extra["sanity"]),
                                 str(pending.get("attack_name") or "boss attack"))
    result = {**pending, "hit": hit, "damage": damage,
              "damage_dice": damage_dice, "resolved": True}
    ent.data.pop("pending_attack", None)
    engine.record_event("enemy_attack", {"actor": ent.id, **result})
    engine._results.append({"kind": "enemy_attack", **result})
    nxt = None
    queue = [str(x) for x in (ent.data.get("pending_attack_queue") or []) if x]
    while queue:
        foe_id = queue.pop(0)
        ent.data["pending_attack_queue"] = list(queue)
        foe = engine.campaign.entity(foe_id)
        if foe is None or foe.kind != "enemy" or not foe.alive():
            continue
        if not engine._shares_place(ent, foe):
            continue
        face, drawn = _stage_face(engine, actor, foe)
        nxt = _pending_from_face(engine, ent, foe, face, drawn)
        break
    if nxt:
        result["next_pending"] = nxt
    else:
        ent.data.pop("pending_attack_queue", None)
    engine._save()
    out = {"ok": True, "kind": "enemy_attack", **result}
    return out
