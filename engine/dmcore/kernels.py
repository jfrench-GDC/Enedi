"""Versioned, declarative rules. A spec contains data, never executable code.

The pool host accepts optional per-actor tracks/clocks, exhaustive die-face
outcome bands, and fixed-hand card struggles. Clocks are bounded counters and
cards are single-use. The Quorum host configures a native Frame/Ledger protocol
with fixed move handlers, authored Attention costs, and win/lose predicates.
"""
from __future__ import annotations

import re
from copy import deepcopy

from .engines import quorum

VERSION = 1
HOST = "pool_spend_roll"
PROTOCOL_HOST = quorum.PROTOCOL_ID
HOSTS = (HOST, PROTOCOL_HOST)
TARGETS = ("self", "actor")
EFFECTS = ("none", "adjust", "adjust_track")
TRACK_KINDS = ("track", "clock")
ICONS = ("skull", "elder_sign", "tentacle", "scroll")
STRUGGLE_OUTCOMES = ("win", "tie", "loss")
STATE_FIELDS = {"balances": "kernel_resources", "tracks": "kernel_tracks", "hands": "kernel_hand"}
_ID = re.compile(r"[a-z][a-z0-9_]{0,31}\Z")


def _object(value, path, required, optional=()):
    if not isinstance(value, dict):
        raise ValueError(f"{path}: expected an object")
    for key in required:
        if key not in value:
            raise ValueError(f"{path}.{key}: required")
    for key in value:
        if key not in required and key not in optional:
            raise ValueError(f"{path}.{key}: unknown field")
    return value


def _integer(value, path, minimum, maximum):
    if type(value) is not int or not minimum <= value <= maximum:
        raise ValueError(f"{path}: expected an integer from {minimum} to {maximum}")


def _choice(value, path, choices):
    if value not in choices:
        raise ValueError(f"{path}: expected one of {', '.join(choices)}")


def _rows(rows, path, *, minimum=1):
    if not isinstance(rows, list) or not minimum <= len(rows) <= 32:
        raise ValueError(f"{path}: expected {minimum}–32 entries")
    seen = set()
    for i, row in enumerate(rows):
        where = f"{path}[{i}]"
        key = row.get("id") if isinstance(row, dict) else None
        if not isinstance(key, str) or not _ID.fullmatch(key):
            raise ValueError(f"{where}.id: expected a lowercase identifier")
        if key in seen:
            raise ValueError(f"{where}.id: duplicate identifier")
        seen.add(key)
        name = row.get("label")
        if not isinstance(name, str) or not name.strip() or len(name) > 80:
            raise ValueError(f"{where}.label: expected 1–80 characters")
        yield where, row


def _limits(rows, path, *, typed=False, minimum=1):
    limits = {}
    for path, row in _rows(rows, path, minimum=minimum):
        fields = ("id", "label", "initial", "maximum")
        _object(row, path, fields + (("kind",) if typed else ()))
        if typed:
            _choice(row["kind"], path + ".kind", TRACK_KINDS)
        _integer(row["maximum"], path + ".maximum", 1, 1000)
        _integer(row["initial"], path + ".initial", 0, row["maximum"])
        limits[row["id"]] = row["maximum"]
    return limits


def _amounts(value, path, allowed, noun):
    if not isinstance(value, dict):
        raise ValueError(f"{path}: expected a {noun} map")
    for key, amount in value.items():
        if key not in allowed:
            raise ValueError(f"{path}.{key}: unknown {noun}")
        _integer(amount, f"{path}.{key}", 1, allowed[key])


def _effect(effect, path, resources, tracks):
    _object(effect, path, ("kind",), ("resource", "track", "amount"))
    kind = effect["kind"]
    _choice(kind, path + ".kind", EFFECTS)
    if kind == "none":
        _object(effect, path, ("kind",))
        return
    key, limits = ("resource", resources) if kind == "adjust" else ("track", tracks)
    _object(effect, path, ("kind", key, "amount"))
    _choice(effect[key], f"{path}.{key}", tuple(limits))
    _integer(effect["amount"], path + ".amount", -1000, 1000)


def _id_list(value, path, allowed, *, minimum=0):
    if not isinstance(value, list) or not minimum <= len(value) <= len(allowed):
        raise ValueError(f"{path}: expected {minimum}–{len(allowed)} entries")
    seen = set()
    for idx, key in enumerate(value):
        _choice(key, f"{path}[{idx}]", allowed)
        if key in seen:
            raise ValueError(f"{path}[{idx}]: duplicate identifier")
        seen.add(key)


def _validate_struggle(value, resources, tracks, action_ids):
    path = "kernels.card_struggle"
    struggle = _object(value, path, ("icons", "hand", "cards"), ("opposition_hand",))
    icons = struggle["icons"]
    _id_list(icons, path + ".icons", ICONS, minimum=1)
    card_ids = []
    for where, card in _rows(struggle["cards"], path + ".cards"):
        _object(card, where, ("id", "label", "icons", "plays"))
        card_ids.append(card["id"])
        _amounts(card["icons"], where + ".icons", dict.fromkeys(icons, 9), "icon")
        if not card["icons"]:
            raise ValueError(f"{where}.icons: expected at least one icon")
        # A defense-only card can be in a hand without granting any player action.
        for at, play in _rows(card["plays"], where + ".plays", minimum=0):
            _object(play, at, ("id", "label", "icon", "icon_cost", "cost", *STRUGGLE_OUTCOMES))
            if play["id"] in action_ids:
                raise ValueError(f"{at}.id: duplicate action identifier")
            action_ids.add(play["id"])
            _choice(play["icon"], at + ".icon", tuple(card["icons"]))
            _integer(play["icon_cost"], at + ".icon_cost", 1, card["icons"][play["icon"]])
            _amounts(play["cost"], at + ".cost", resources, "resource")
            for branch in STRUGGLE_OUTCOMES:
                _effect(play[branch], f"{at}.{branch}", resources, tracks)
    _id_list(struggle["hand"], path + ".hand", tuple(card_ids), minimum=1)
    if "opposition_hand" in struggle:
        _id_list(struggle["opposition_hand"], path + ".opposition_hand", tuple(card_ids))


def validate(value: dict) -> dict:
    """Return a detached spec, or reject it with a field-addressed error."""
    spec = _object(value, "kernels", ("version", "host"),
                   ("resources", "actions", "tracks", "card_struggle", "protocol"))
    _integer(spec["version"], "kernels.version", VERSION, VERSION)
    _choice(spec["host"], "kernels.host", HOSTS)
    if spec["host"] == PROTOCOL_HOST:
        _object(spec, "kernels", ("version", "host", "protocol"))
        quorum.validate_protocol(spec["protocol"])
        return deepcopy(spec)
    _object(spec, "kernels", ("version", "host", "resources", "actions"),
            ("tracks", "card_struggle"))
    minimum = 0 if "card_struggle" in spec else 1
    resources = _limits(spec["resources"], "kernels.resources", minimum=minimum)
    tracks = _limits(spec["tracks"], "kernels.tracks", typed=True) if "tracks" in spec else {}
    action_ids = set()
    for path, row in _rows(spec["actions"], "kernels.actions", minimum=minimum):
        _object(row, path, ("id", "label", "target", "cost"), ("hit", "roll", "miss"))
        action_ids.add(row["id"])
        _choice(row["target"], path + ".target", TARGETS)
        _amounts(row["cost"], path + ".cost", resources, "resource")
        roll = None
        if "roll" in row:
            roll = _object(row["roll"], path + ".roll", ("sides",), ("threshold", "outcomes"))
            _integer(roll["sides"], path + ".roll.sides", 2, 100)
        if roll and "outcomes" in roll:
            _object(roll, path + ".roll", ("sides", "outcomes"))
            _object(row, path, ("id", "label", "target", "cost", "roll"))
            covered = set()
            for at, band in _rows(roll["outcomes"], path + ".roll.outcomes"):
                _object(band, at, ("id", "label", "min", "max", "effect"))
                _integer(band["min"], at + ".min", 1, roll["sides"])
                _integer(band["max"], at + ".max", band["min"], roll["sides"])
                faces = set(range(band["min"], band["max"] + 1))
                if faces & covered:
                    raise ValueError(f"{at}: outcome ranges overlap")
                covered.update(faces)
                _effect(band["effect"], at + ".effect", resources, tracks)
            if len(covered) != roll["sides"]:
                raise ValueError(f"{path}.roll.outcomes: each die face needs an outcome")
            continue
        if "hit" not in row:
            raise ValueError(f"{path}.hit: required")
        if roll:
            _object(roll, path + ".roll", ("sides", "threshold"))
            _integer(roll["threshold"], path + ".roll.threshold", 1, roll["sides"])
        elif "miss" in row:
            raise ValueError(f"{path}.miss: requires a roll")
        for branch in ("hit", "miss"):
            if branch in row:
                _effect(row[branch], f"{path}.{branch}", resources, tracks)
    if "card_struggle" in spec:
        _validate_struggle(spec["card_struggle"], resources, tracks, action_ids)
    if not action_ids:
        raise ValueError("kernels.actions: at least one action or card play is required")
    return deepcopy(spec)


def vocabulary() -> dict:
    return {"version": VERSION, "hosts": list(HOSTS), "targets": list(TARGETS),
            "effects": list(EFFECTS), "track_kinds": list(TRACK_KINDS), "icons": list(ICONS),
            "struggle_outcomes": list(STRUGGLE_OUTCOMES),
            "protocols": {PROTOCOL_HOST: quorum.protocol_vocabulary()},
            "templates": {HOST: starter(), "card_struggle": card_starter(),
                          PROTOCOL_HOST: protocol_starter()}}


_STARTER_MOVE_OPS = {
    "cite": "add_cites",
    "challenge": "open_challenge",
    "revise": "amend_warrant",
    "propose": "insert_warrant",
    "retrieve": "reveal_fact",
    "seal": "seal_frame",
    "pass": "wait",
}


def protocol_starter() -> dict:
    """A new protocol names each Frame operation so move ids need not be the shipped words."""
    protocol = quorum.default_protocol()
    for row in protocol["moves"]:
        row["op"] = _STARTER_MOVE_OPS[row["id"]]
    return {"version": VERSION, "host": PROTOCOL_HOST, "protocol": protocol}


def quorum_protocol_for(ruleset: str, spec: dict | None):
    """Select mechanics from the pinned host; only the built-in uses defaults."""
    if spec is not None:
        if spec["host"] == PROTOCOL_HOST:
            return quorum.validate_protocol(spec["protocol"])
    elif ruleset == "quorum":
        return quorum.DEFAULT_PROTOCOL
    return None


def starter() -> dict:
    return {
        "version": VERSION, "host": HOST,
        "resources": [
            {"id": "effort", "label": "Effort", "initial": 2, "maximum": 3},
            {"id": "guard", "label": "Guard", "initial": 5, "maximum": 5},
        ],
        "actions": [
            {"id": "refresh", "label": "Refresh effort", "target": "self",
             "cost": {}, "hit": {"kind": "adjust", "resource": "effort", "amount": 3}},
            {"id": "strike", "label": "Strike", "target": "actor",
             "cost": {"effort": 1}, "roll": {"sides": 20, "threshold": 10},
             "hit": {"kind": "adjust", "resource": "guard", "amount": -2}},
        ],
    }


def card_starter() -> dict:
    """Original, fixed-hand example with both table and card actions."""
    spec = starter()
    spec["tracks"] = [
        {"id": "resolve", "label": "Resolve", "kind": "track", "initial": 2, "maximum": 3},
        {"id": "alarm", "label": "Alarm", "kind": "clock", "initial": 0, "maximum": 4},
    ]
    spec["actions"].append({
        "id": "survey", "label": "Survey", "target": "self", "cost": {},
        "roll": {"sides": 6, "outcomes": [
            {"id": "setback", "label": "Setback", "min": 1, "max": 2,
             "effect": {"kind": "adjust_track", "track": "alarm", "amount": 2}},
            {"id": "opening", "label": "Opening", "min": 3, "max": 5,
             "effect": {"kind": "adjust_track", "track": "alarm", "amount": 1}},
            {"id": "clear", "label": "Clear", "min": 6, "max": 6,
             "effect": {"kind": "adjust_track", "track": "resolve", "amount": 1}},
        ]},
    })
    spec["card_struggle"] = {
        "icons": ["scroll", "tentacle"],
        "hand": ["lantern_notes"], "opposition_hand": ["tangled_mark"],
        "cards": [
            {"id": "lantern_notes", "label": "Lantern Notes", "icons": {"scroll": 2, "tentacle": 1},
             "plays": [
                 {"id": "interpret", "label": "Interpret the mark", "icon": "scroll",
                  "icon_cost": 1, "cost": {"effort": 1},
                  "win": {"kind": "adjust_track", "track": "resolve", "amount": -1},
                  "tie": {"kind": "none"}, "loss": {"kind": "none"}},
                 {"id": "unravel", "label": "Unravel the mark", "icon": "tentacle",
                  "icon_cost": 1, "cost": {"effort": 1},
                  "win": {"kind": "none"}, "tie": {"kind": "none"},
                  "loss": {"kind": "adjust_track", "track": "alarm", "amount": 1}},
             ]},
            {"id": "tangled_mark", "label": "Tangled Mark", "icons": {"scroll": 1, "tentacle": 2},
             "plays": []},
        ],
    }
    return spec


def actions(spec):
    """Card play IDs share the ordinary action namespace and target another actor."""
    yield from spec["actions"]
    for card in spec.get("card_struggle", {}).get("cards", []):
        for play in card["plays"]:
            yield {**play, "target": "actor", "card": card["id"]}


def initial_resources(spec: dict) -> dict:
    return {row["id"]: row["initial"] for row in spec["resources"]}


def initial_actor_state(spec, *, opposition=False):
    state = {"kernel_resources": initial_resources(spec)}
    if "tracks" in spec:
        state["kernel_tracks"] = {row["id"]: row["initial"] for row in spec["tracks"]}
    if struggle := spec.get("card_struggle"):
        state["kernel_hand"] = list(struggle.get("opposition_hand" if opposition else "hand",
                                                struggle["hand"]))
    return state


def _cards(spec):
    return {card["id"]: card for card in spec.get("card_struggle", {}).get("cards", [])}


def valid_actor_state(spec, state):
    for field, rows in (("kernel_resources", spec["resources"]), ("kernel_tracks", spec.get("tracks"))):
        if rows is None:
            continue
        limits = {row["id"]: row["maximum"] for row in rows}
        pool = state.get(field)
        if not (isinstance(pool, dict) and pool.keys() == limits.keys()
                and all(type(value) is int and 0 <= value <= limits[key] for key, value in pool.items())):
            return False
    if "card_struggle" in spec:
        try:
            _id_list(state.get("kernel_hand"), "hand", tuple(_cards(spec)))
        except ValueError:
            return False
    return True


def cost_block(action, balance, hand):
    if "card" in action and action["card"] not in hand:
        return "Card is not in hand"
    if any(balance.get(key, 0) < cost for key, cost in action["cost"].items()):
        return "Not enough resources"
    return ""


def preview(value, action_id, face=1, *, balances=None, hands=None, tracks=None):
    """Run an unsaved draft against fixed sample actors without a state store.

    Optional ``balances`` / ``hands`` / ``tracks`` replace the sample actor
    slices so the Rules editor can dry-run affordability without a live desk.
    Face is a fixed die result (no campaign roller).
    """
    spec = validate(value)
    if spec["host"] != HOST:
        raise ValueError("This host requires a campaign to play protocol moves")
    if not isinstance(action_id, str):
        raise ValueError("action: expected an action identifier")
    action = next((row for row in actions(spec) if row["id"] == action_id), None)
    if action is None:
        raise ValueError("action: unknown action")
    participants = {actor: initial_actor_state(spec, opposition=actor != "player")
                    for actor in ("player", "sample_target")}
    state = {key: {actor: data[field] for actor, data in participants.items()}
             for key, field in STATE_FIELDS.items() if field in participants["player"]}
    if balances is not None:
        if not isinstance(balances, dict):
            raise ValueError("balances: expected an actor map")
        state["balances"] = deepcopy(balances)
    if "tracks" in state and tracks is not None:
        if not isinstance(tracks, dict):
            raise ValueError("tracks: expected an actor map")
        state["tracks"] = deepcopy(tracks)
    if "hands" in state and hands is not None:
        if not isinstance(hands, dict):
            raise ValueError("hands: expected an actor map")
        state["hands"] = deepcopy(hands)
    before = {"before": deepcopy(state["balances"])}
    before.update({f"before_{key}": deepcopy(state[key])
                   for key in ("tracks", "hands") if key in state})
    target = "player" if action["target"] == "self" else "sample_target"
    return {**before, **resolve(spec, action_id, "player", target, roll_die=lambda _: face, **state)}


def resolve(spec, action_id, actor, target, balances, roll_die, *, tracks=None, hands=None):
    """Resolve on a copy. The caller supplies authorized actors and owns commit."""
    action = next((row for row in actions(spec) if row["id"] == action_id), None)
    if action is None:
        raise ValueError("Unknown action")
    if action["target"] == "self":
        if target and target != actor:
            raise ValueError("This action targets yourself")
        target = actor
    elif not target or target == actor:
        raise ValueError("Choose another actor")
    state = {"balances": balances}
    if "tracks" in spec:
        state["tracks"] = tracks or {}
    if "card_struggle" in spec:
        state["hands"] = hands or {}
    for member in (actor, target):
        actor_state = {STATE_FIELDS[key]: values.get(member) for key, values in state.items()}
        if not valid_actor_state(spec, actor_state):
            raise ValueError("Target is not available")
    hand = state.get("hands", {}).get(actor, [])
    if reason := cost_block(action, balances[actor], hand):
        raise ValueError(reason)
    if "card" in action:
        cards = _cards(spec)
        icon = action["icon"]
        strength = cards[action["card"]]["icons"].get(icon, 0)
        if strength < action["icon_cost"]:
            raise ValueError("Not enough icons on card")
        # Committing spends the whole card. Its matching icons count once; the
        # opponent's matching icons defend passively and are not consumed.
        opposition = sum(cards[card]["icons"].get(icon, 0) for card in hands[target])
        branch = "win" if strength > opposition else "loss" if strength < opposition else "tie"
    after = deepcopy(state)
    for key, cost in action["cost"].items():
        after["balances"][actor][key] -= cost
    roll = action.get("roll")
    face = roll_die(roll["sides"]) if roll else None
    if roll:
        _integer(face, "roll", 1, roll["sides"])
    result = {"action": action_id, "target": target, "roll": face}
    if "card" in action:
        after["hands"][actor].remove(action["card"])
        effect = action[branch]
        result["outcome"] = {"id": branch, "label": branch.title()}
        result["struggle"] = {"card": action["card"], "icon": icon, "icon_cost": action["icon_cost"],
                              "strength": strength, "opposition": opposition}
    elif roll and "outcomes" in roll:
        band = next(row for row in roll["outcomes"] if row["min"] <= face <= row["max"])
        effect = band["effect"]
        result["outcome"] = {key: band[key] for key in ("id", "label")}
    else:
        hit = roll is None or face >= roll["threshold"]
        result["hit"] = hit
        effect = action.get("hit" if hit else "miss", {"kind": "none"})
    if effect["kind"] == "adjust":
        key = effect["resource"]
        limit = next(row["maximum"] for row in spec["resources"] if row["id"] == key)
        after["balances"][target][key] = min(limit, max(0, after["balances"][target][key] + effect["amount"]))
    elif effect["kind"] == "adjust_track":
        key = effect["track"]
        limit = next(row["maximum"] for row in spec["tracks"] if row["id"] == key)
        after["tracks"][target][key] = min(limit, max(0, after["tracks"][target][key] + effect["amount"]))
    return {**result, **after}
