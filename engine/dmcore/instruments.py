"""Game instruments.

A roll keeps its identity. Readings reuse it. A card definition and a card in
hand are different things. A symbol's meaning belongs to the scenario. A
campaign accepts a transition once, and a rejected roster leaves the current
one in place.
"""

from __future__ import annotations

import copy

from .dice import normalise_face
from .procedures import ProcedureError


def capture(dice: list, indices: list, *, roll_id: str = "roll") -> dict:
    """Show one face of each die. A blank face is present. A missing die is not."""
    if len(dice) != len(indices):
        raise ProcedureError("each die needs an index")
    shown = []
    for die, index in zip(dice, indices):
        shown.append(_show(die, index))
    return {
        "id": roll_id,
        "revision": 0,
        "original": copy.deepcopy(shown),
        "faces": shown,
        "readings": {},
    }


def pool(roll: dict) -> dict:
    """Attribute points on the faces showing now. An absent attribute is omitted."""
    totals: dict[str, int] = {}
    for face in roll["faces"]:
        for attr, points in face["face"].items():
            totals[attr] = totals.get(attr, 0) + int(points)
    roll["readings"]["pool"] = {"revision": roll["revision"], "value": dict(totals)}
    return dict(totals)


def proficiency(dice: list, attribute: str) -> int:
    """Matching unlocked faces on the dice themselves, not the points showing."""
    count = 0
    for die in dice:
        locked = set(die.get("locked") or [])
        for index, face in enumerate(die.get("faces") or [], start=1):
            if index in locked:
                continue
            if attribute in normalise_face(face):
                count += 1
    return count


def spend(showing: dict, attribute: str, amount: int) -> dict:
    """Spend points that are showing. The dice, and therefore proficiency, stay."""
    recorded = record_spend(showing, {attribute: amount})
    return recorded["remaining"]


def record_check(roll: dict, modifiers: list, ruling: str) -> dict:
    """The raw faces, each modifier, and the ruling that used them."""
    raw = copy.deepcopy(roll.get("faces") or roll.get("original") or [])
    modified = copy.deepcopy(raw)
    for change in modifiers:
        for face in modified:
            if face.get("index") == change.get("index"):
                face["raw"] = change.get("raw", face.get("raw"))
                if "face" in change:
                    face["face"] = copy.deepcopy(change["face"])
    return {
        "raw": raw,
        "modified": modified,
        "ruling": ruling,
        "revision": roll.get("revision", 0),
        "sources": [change.get("source") for change in modifiers],
    }


def record_spend(showing: dict, bundle: dict) -> dict:
    """The exact points spent, what remains, and the excess that was not asked for."""
    remaining = dict(showing)
    excess = {}
    for attribute, amount in bundle.items():
        have = int(remaining.get(attribute) or 0)
        if amount < 0 or have < amount:
            raise ProcedureError("UNAFFORDABLE")
        left = have - int(amount)
        excess[attribute] = left
        if left:
            remaining[attribute] = left
        else:
            remaining.pop(attribute, None)
    return {"spent": dict(bundle), "remaining": remaining, "excess": excess}


def record_comparison(left: int, right: int, direction: str, *, equality: str = "succeed") -> dict:
    """Both operands, the direction, and the signed margin."""
    if direction == "higher":
        margin = int(left) - int(right)
    elif direction == "lower":
        margin = int(right) - int(left)
    else:
        raise ProcedureError(f"unknown direction {direction}")
    success = margin > 0 or (margin == 0 and equality == "succeed")
    return {
        "left": int(left),
        "right": int(right),
        "direction": direction,
        "margin": margin,
        "equality": equality,
        "success": success,
    }


def bank(roll: dict, owner: str, expiry: str) -> dict:
    """A kept result belongs to someone and ends at a named boundary."""
    return {
        "owner": owner,
        "expiry": expiry,
        "revision": roll.get("revision", 0),
        "faces": copy.deepcopy(roll.get("faces") or []),
    }


def expend(die: dict) -> dict:
    """A spent die cannot be spent again."""
    if die.get("expended"):
        raise ProcedureError("UNAFFORDABLE")
    die["expended"] = True
    return die


def numeric_roll(faces: list, *, roll_id: str = "dice") -> dict:
    """A captured numeric roll. Later readings do not draw again."""
    shown = [{"index": index, "raw": int(face)} for index, face in enumerate(faces, start=1)]
    return {"id": roll_id, "revision": 0, "original": copy.deepcopy(shown), "faces": shown, "readings": {}}


def read_numeric(roll: dict, reading: str, *, bonus: int = 0) -> dict:
    raw = [int(face["raw"]) for face in roll["faces"]]
    if not raw:
        raise ProcedureError("missing die")
    if reading == "highest":
        value = max(raw)
    elif reading == "sum":
        value = sum(raw)
    elif reading == "lowest":
        value = min(raw)
    else:
        raise ProcedureError(f"unknown reading {reading}")
    value += bonus
    record = {"revision": roll["revision"], "value": value, "bonus": bonus}
    roll["readings"][reading] = record
    return dict(record)


def reroll_face(roll: dict, index: int, raw: int) -> dict:
    """Replace one showing face. The original capture stays. Old readings do not."""
    found = False
    for face in roll["faces"]:
        if face["index"] == index:
            face["raw"] = int(raw)
            found = True
    if not found:
        raise ProcedureError("missing die")
    roll["revision"] += 1
    roll["readings"] = {}
    return roll


def exchange(zones: dict, left: str, right: str) -> dict:
    """Swap two instances, or move neither. Capacity is checked before either moves."""
    found = []
    for name, zone in zones.items():
        for index, item in enumerate(zone.get("members") or []):
            if item == left or item == right:
                found.append((name, index, item))
    if len(found) != 2 or found[0][2] == found[1][2]:
        raise ProcedureError("INVALID_TARGET")
    (zone_a, index_a, _), (zone_b, index_b, _) = found
    card_a, card_b = found[0][2], found[1][2]
    if not _accepts(zones[zone_b], card_a) or not _accepts(zones[zone_a], card_b):
        raise ProcedureError("WRONG_KIND")
    zones[zone_a]["members"][index_a], zones[zone_b]["members"][index_b] = card_b, card_a
    return zones


def _accepts(zone: dict, card: str) -> bool:
    allow = zone.get("allow")
    return allow is None or card in allow


def draw_many(supply: list, discard: list, count: int, *, policy: str = "stop") -> dict:
    """Draw up to count. The policy names what the first empty draw does."""
    supply = list(supply)
    discard = list(discard)
    drawn = []
    reshuffled = False
    for _ in range(count):
        step = draw_from(supply, discard, policy=policy if not reshuffled else "stop")
        supply, discard = step["supply"], step["discard"]
        reshuffled = reshuffled or bool(step.get("reshuffled"))
        if step["drawn"] is None:
            reason = {
                "stop": "empty_supply",
                "remainder": "remainder",
                "end": "end_scenario",
                "consequence": "consequence",
            }.get(policy, "empty_supply")
            return {
                "drawn": drawn, "supply": supply, "discard": discard,
                "reshuffled": reshuffled, "reason": reason,
            }
        drawn.append(step["drawn"])
    return {"drawn": drawn, "supply": supply, "discard": discard, "reshuffled": reshuffled}


def draw_from(supply: list, discard: list, *, policy: str = "stop") -> dict:
    """Draw one. An empty discard cannot refill the supply a second time."""
    supply = list(supply)
    discard = list(discard)
    reshuffled = False
    if not supply and policy == "reshuffle":
        if not discard:
            return {"drawn": None, "supply": supply, "discard": discard, "reason": "empty_supply"}
        supply = list(discard)
        discard = []
        reshuffled = True
    if not supply:
        return {"drawn": None, "supply": supply, "discard": discard, "reason": "empty_supply"}
    drawn = supply.pop(0)
    return {"drawn": drawn, "supply": supply, "discard": discard, "reshuffled": reshuffled}


def compile_symbols(reachable: list, bindings: list, *, policy: str = "replace") -> list:
    """Every symbol a face can show needs a default, a no-effect, or a binding."""
    issues = []
    for symbol in reachable:
        rows = [row for row in bindings if row.get("symbol") == symbol]
        if not rows:
            issues.append({"symbol": symbol, "message": f"{symbol} has no binding"})
            continue
        try:
            resolve_symbol(symbol, rows, policy=policy)
        except ProcedureError as exc:
            issues.append({"symbol": symbol, "message": str(exc)})
    return issues


def bag_view(order: list, who: str) -> dict:
    """A player may see how many remain. The order stays with the table."""
    if who == "gm":
        return {"count": len(order), "order": list(order)}
    return {"count": len(order)}


def seal(token: str, source: str) -> dict:
    """A sealed token leaves play, tied to the thing that sealed it."""
    return {"token": token, "zone": "unavailable", "source": source}


def contribute(card: dict, icons: list) -> dict:
    """Printed icons can count without playing the card or paying its cost."""
    selected = [icon for icon in card.get("icons") or [] if icon in icons]
    return {"card": card.get("id"), "icons": selected, "count": len(selected), "paid": 0}


def resolve_symbol(symbol: str, bindings: list, *, policy: str = "replace") -> dict:
    """The scenario's binding for a face. Two bindings at one priority are an error."""
    rows = [row for row in bindings if row.get("symbol") == symbol]
    if not rows:
        raise ProcedureError("MISSING_REFERENCE")
    by_priority: dict[int, list] = {}
    for row in rows:
        by_priority.setdefault(int(row.get("priority") or 0), []).append(row)
    top = max(by_priority)
    chosen = by_priority[top]
    if len(chosen) > 1 and policy != "combine":
        raise ProcedureError("duplicate binding")
    if policy == "combine":
        return {
            "symbol": symbol,
            "value": sum(int(row.get("value") or 0) for row in chosen),
            "again": any(row.get("again") for row in chosen),
        }
    row = chosen[0]
    return {"symbol": symbol, "value": int(row.get("value") or 0), "again": bool(row.get("again"))}


def check_deck(cards: list, rules: dict) -> list:
    """Independent deck issues. A ban wins unless a named exception names that card."""
    issues = []
    bans = set(rules.get("ban") or [])
    exceptions = set(rules.get("exception") or [])
    for card in cards:
        if card["id"] in bans and card["id"] not in exceptions:
            issues.append({"card": card["id"], "rule": "ban", "message": f"{card['id']} is banned"})
    size = rules.get("size")
    if size is not None and len(cards) != int(size):
        issues.append({"card": "", "rule": "size", "message": f"the deck has {len(cards)} cards, and the limit is {size}"})
    copies: dict[str, int] = {}
    for card in cards:
        copies[card["id"]] = copies.get(card["id"], 0) + 1
    limit = rules.get("copies")
    if limit is not None:
        for card_id, count in copies.items():
            if count > int(limit):
                issues.append({"card": card_id, "rule": "copies", "message": f"{card_id} appears {count} times"})
    need = rules.get("require") or []
    have = set(copies)
    for card_id in need:
        if card_id not in have:
            issues.append({"card": card_id, "rule": "require", "message": f"{card_id} is required"})
    return issues


def launch_deck(cards: list, rules: dict) -> dict:
    """A draft may be incomplete. Launch refuses it."""
    issues = check_deck(cards, rules)
    return {"ok": not issues, "issues": issues, "launched": not issues}


def check_loadout(card: dict, state: dict) -> list:
    """A card can be legal in the deck and illegal to equip."""
    issues = []
    slots = state.get("slots") or {}
    need = card.get("slots") or []
    for slot in need:
        if slot not in slots:
            issues.append({"card": card["id"], "rule": "slot", "message": f"{card['id']} needs {slot}"})
        elif int(slots[slot]) < 1:
            issues.append({"card": card["id"], "rule": "slot", "message": f"{slot} is full"})
    return issues


def reachable(places: dict, start: str, *, movement: str = "walk") -> list:
    """Places a traveller can enter, in edge order. Hidden fields stay off this list."""
    if start not in places:
        raise ProcedureError("MISSING_REFERENCE")
    seen = {start}
    order = []
    edge = list((places[start].get("edges") or []))
    while edge:
        step = edge.pop(0)
        if step.get("blocked") or step.get("movement", "walk") != movement:
            continue
        dest = step["to"]
        if dest in seen or dest not in places:
            continue
        seen.add(dest)
        order.append(dest)
        edge.extend(places[dest].get("edges") or [])
    return order


def occupy(actor: str, place: str) -> dict:
    """Standing in a place is not the same as being engaged."""
    return {"actor": actor, "place": place, "engaged": None}


def engage(actor: str, enemy: str) -> dict:
    return {"actor": actor, "enemy": enemy}


def keyword(label: str) -> dict:
    """A printed word does nothing until a procedure is bound to it."""
    return {"label": label, "executes": False}


def advance(sequence: dict, stage: str, receipt: str) -> dict:
    """One completion receipt pays once, even if the same card is flipped again."""
    paid = sequence.setdefault("receipts", {})
    if receipt in paid:
        return paid[receipt]
    result = {"stage": stage, "receipt": receipt, "paid": True, "sequence": sequence["id"]}
    paid[receipt] = result
    sequence["current"] = stage
    return result


def place_view(place: dict, who: str) -> dict:
    """A known name is not the place's hidden fields."""
    shown = {"id": place["id"], "name": place.get("name") or place["id"]}
    if who == "gm":
        shown["hidden"] = copy.deepcopy(place.get("hidden") or {})
    return shown


def transition(campaign: dict, candidate: dict, receipt: str) -> dict:
    """Commit one roster change. The same receipt does not grant it again."""
    applied = campaign.setdefault("receipts", {})
    if receipt in applied:
        return applied[receipt]
    issues = list(candidate.get("issues") or [])
    if issues:
        return {"ok": False, "issues": issues, "campaign": campaign}
    nxt = copy.deepcopy(campaign)
    nxt["roster"] = copy.deepcopy(candidate.get("roster") or [])
    nxt["scenario"] = candidate.get("scenario") or campaign.get("scenario")
    result = {"ok": True, "receipt": receipt, "campaign": nxt}
    applied[receipt] = result
    nxt.setdefault("receipts", {})[receipt] = result
    return result


def _show(die: dict, index: int) -> dict:
    faces = die.get("faces")
    if not faces:
        raise ProcedureError(f"missing die {die.get('id') or ''}".strip())
    if not isinstance(index, int) or isinstance(index, bool) or index < 1 or index > len(faces):
        raise ProcedureError("invalid face")
    face = normalise_face(faces[index - 1])
    return {"die": die.get("id"), "index": index, "face": face, "blank": not face}
