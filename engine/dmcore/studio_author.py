"""Merge the native Board's editable projection into the authoritative document."""

import argparse
import json
import sys
from pathlib import Path

from .author import _merge, check_document, document_revision, read_document, save_document
from . import paths


def _csv(value):
    return [part.strip() for part in value.split(",") if part.strip()]


def _lines(value):
    return [part.strip() for part in value.splitlines() if part.strip()]


def _number(value):
    return float(value)


def _integer(value):
    return int(value)


def _sound(value):
    if not value["file"]:
        return None
    return {"file": value["file"], "gain": float(value["gain"])} if value["gain"] else value["file"]


def _set(row, key, value, convert=None):
    if value in ("", None):
        row.pop(key, None)
    else:
        converted = convert(value) if convert else value
        if converted is None:
            row.pop(key, None)
        else:
            row[key] = converted


def _fields(row, before, after, spec):
    for field in after.keys() | before.keys():
        if before.get(field) == after.get(field):
            continue
        if field not in spec:
            raise ValueError(f"{field.replace('_', ' ').capitalize()} is not writable on the Board yet.")
        name, convert = spec[field]
        _set(row, name, after.get(field), convert)


def _spec(*names, **aliases):
    return {**{name: (name, None) for name in names}, **aliases}


def _rows(raw, before, after, apply, key="id"):
    """Keep unknown rows and unknown fields in known rows; edit only tracked identities."""
    if before == after:
        return raw
    if raw is not None and not isinstance(raw, list):
        raise ValueError("This collection uses a format the Board cannot edit yet.")
    raw = raw or []
    originals = {row[key]: row for row in before}
    edited = {row[key]: row for row in after}
    if len(originals) != len(before) or len(edited) != len(after):
        raise ValueError(f"Each edited row needs a unique {key}.")
    known = {}
    for row in raw:
        if isinstance(row, dict) and row.get(key) in originals:
            if row[key] in known:
                raise ValueError(f"Duplicate authored {key}: {row[key]}")
            known[row[key]] = row
    if known.keys() != originals.keys():
        raise ValueError("The Board's rows no longer match the source.")
    if any(isinstance(row, dict) and row.get(key) in edited.keys() - originals.keys() for row in raw):
        raise ValueError(f"An added {key} already exists in the source.")
    result = []
    # Existing rows may be omitted from the native projection. Keep those rows
    # in place while replacing the projected rows in their draft order.
    pending = iter(apply(dict(known.get(row[key], {})), originals.get(row[key], {}), row)
                   for row in after)
    for row in raw:
        if isinstance(row, dict) and row.get(key) in originals:
            replacement = next(pending, None)
            if replacement is not None:
                result.append(replacement)
        else:
            result.append(row)
    return result + list(pending)


def _feature(row, before, after):
    special = {"check", "prose", "fail_sound", "partial_sound", "open_sound", "cost"}
    _fields(row, {k: v for k, v in before.items() if k not in special},
            {k: v for k, v in after.items() if k not in special},
            _spec("id", "name", "text", "hidden", "requires_item", "blocked_by", "text_unblocked",
                  "wake_encounter", words=("words", _csv)))
    for key, spec in [("check", _spec("ability", "tag", dc=("dc", _integer), partial=("partial", _integer))),
                      ("prose", _spec("fail", "partial", "open"))]:
        if before.get(key) != after.get(key):
            nested = dict(row.get(key) or {})
            _fields(nested, before.get(key, {}), after[key], spec)
            if nested:
                row[key] = nested
            else:
                row.pop(key, None)
    if before.get("cost") != after.get("cost"):
        cost = after.get("cost")
        if isinstance(cost, dict) and cost:
            row["cost"] = {str(k): int(v) for k, v in cost.items()}
        elif not cost:
            row.pop("cost", None)
    _sounds(row, before, after, {"fail_sound": "fail", "partial_sound": "partial", "open_sound": "open"})
    return row


def _sounds(row, before, after, fields):
    sounds = dict(row.get("sounds") or {})
    for key, name in fields.items():
        if before.get(key) != after.get(key):
            _set(sounds, name, after.get(key), _sound)
    if sounds:
        row["sounds"] = sounds
    else:
        row.pop("sounds", None)


def _lock_from_door(door):
    """Runtime exit_locks entry for one Studio door (item / force / puzzle OR).

    Item+fact alone stay legacy AND (both required). Force or a puzzle feature
    opens OR mode: key, puzzle, force, and fact each become an ``any`` branch.
    """
    if not door.get("locked"):
        return None
    hint = str(door.get("hint") or "").strip() or "that way is barred"
    item = str(door.get("opens_with") or "").strip()
    feature = str(door.get("opens_with_feature") or "").strip()
    fact = str(door.get("requires_fact") or "").strip()
    force_body = None
    if door.get("force"):
        ability = str(door.get("force_ability") or door.get("force_cost_ability") or "").strip()
        cost_ability = str(door.get("force_cost_ability") or ability).strip()
        check = {}
        if ability:
            check["ability"] = ability
        tag = str(door.get("force_tag") or "").strip()
        if tag:
            check["tag"] = tag
        for key, src in (("dc", "force_dc"), ("partial", "force_partial")):
            raw = door.get(src)
            if raw in ("", None):
                continue
            check[key] = int(raw)
        force_body = {}
        if check:
            force_body["check"] = check
        cost_raw = door.get("force_cost")
        if cost_ability and cost_raw not in ("", None):
            force_body["cost"] = {cost_ability: int(cost_raw)}
        label = str(door.get("force_label") or "").strip()
        if label:
            force_body["label"] = label
        prose = {}
        for dst, src in (("fail", "force_fail"), ("partial", "force_partial_line"),
                         ("success", "force_success")):
            text = str(door.get(src) or "").strip()
            if text:
                prose[dst] = text
        if prose:
            force_body["prose"] = prose
        for effect_key, src in (("partial_effect", "force_partial_damage"),
                                ("fail_effect", "force_fail_damage")):
            raw = door.get(src)
            if raw in ("", None):
                continue
            force_body[effect_key] = {"damage": int(raw)}
    lock = {"hint": hint}
    if force_body:
        lock["force"] = force_body
    use_any = bool(force_body) or bool(feature)
    if use_any:
        branches = []
        if item:
            branches.append({"requires_item": item})
        if feature:
            branches.append({"requires_feature_open": feature})
        if fact:
            branches.append({"requires_fact": fact})
        if force_body:
            branches.append({"requires_forced": True})
        if branches:
            lock["any"] = branches
    else:
        if item:
            lock["requires_item"] = item
        if fact:
            lock["requires_fact"] = fact
    return lock


def _sync_exit_locks(row, doors, exits):
    """Rewrite play locks from Studio doors. Unlocked exits drop their lock."""
    authored = {str(d.get("to") or ""): d for d in doors if d.get("locked") and d.get("to")}
    next_locks = {}
    for dest, door in authored.items():
        built = _lock_from_door(door)
        if built:
            next_locks[dest] = built
    if next_locks:
        row["exit_locks"] = next_locks
    else:
        row.pop("exit_locks", None)
    _ = exits  # exits define the graph; locks only exist for locked doors


def _place(row, before, after):
    special = {"features", "clock", "clocks", "layers", "doors", "ambience_triggers", "exits"}
    _fields(row, {k: v for k, v in before.items() if k not in special},
            {k: v for k, v in after.items() if k not in special},
            _spec("id", "name", "description", "ambience", "music", "surface",
                  ambience_gain=("ambience_gain", _number), music_gain=("music_gain", _number),
                  climate=("environment", None), environment=("modifies", json.loads)))
    if before.get("ambience_triggers", []) != after["ambience_triggers"]:
        raise ValueError("Ambience triggers are a Studio preview.")
    if before.get("exits", []) != after.get("exits", []):
        old_exits = row.get("exits", [])
        if isinstance(old_exits, str):
            old_exits = _csv(old_exits)
        if not isinstance(old_exits, list):
            raise ValueError("This exits collection uses a format the Board cannot edit yet.")
        known = {}
        extras = []
        for exit in old_exits:
            identity = exit.get("id") if isinstance(exit, dict) else exit if isinstance(exit, str) else None
            if identity and identity in before.get("exits", []):
                if identity in known:
                    raise ValueError(f"Duplicate exit: {identity}")
                known[identity] = exit
            else:
                extras.append(exit)
        row["exits"] = [known.get(id, id) for id in after["exits"]] + extras
    if before.get("features", []) != after["features"]:
        row["features"] = _rows(row.get("features"), before.get("features", []), after["features"], _feature)
    if before.get("doors", []) != after["doors"]:
        def door(existing, old, edit):
            _fields(existing, old, edit, _spec(
                "to", "locked", "force", "template_id",
                opens_with=("opens_with", None),
                opens_with_feature=("opens_with_feature", None),
                requires_fact=("requires_fact", None),
                hint=("hint", None),
                force_label=("force_label", None),
                force_ability=("force_ability", None),
                force_tag=("force_tag", None),
                force_dc=("force_dc", None),
                force_partial=("force_partial", None),
                force_cost_ability=("force_cost_ability", None),
                force_cost=("force_cost", None),
                force_fail=("force_fail", None),
                force_partial_line=("force_partial_line", None),
                force_success=("force_success", None),
                force_partial_damage=("force_partial_damage", None),
                force_fail_damage=("force_fail_damage", None),
            ))
            return existing
        row["doors"] = _rows(row.get("doors"), before.get("doors", []), after["doors"], door, "to")
        _sync_exit_locks(row, after["doors"], after.get("exits") or [])
    if before.get("clock", []) != after["clock"]:
        row["clock"] = _sequence(row.get("clock"), before.get("clock", []), after["clock"],
                                 _plain(_spec(
                                     "text", "encounter", "climate", "stinger", "sfx",
                                     "miss_text", "ability", "status", "event",
                                     verb=("do", None),
                                     after_round=("after_round", _integer),
                                     chance=("chance", None),
                                     chance_die=("chance_die", None),
                                     chance_refund=("chance_refund", None),
                                 )))
    if before.get("clocks") != after.get("clocks") and "clocks" in after:
        # New entity-attached clocks list (schedule/progress). Pass through when present.
        row["clocks"] = after.get("clocks") or []
        if not row["clocks"]:
            row.pop("clocks", None)
    if before.get("layers", []) != after["layers"]:
        def layer(existing, old, edit):
            if old.get("triggers", []) != edit["triggers"]:
                raise ValueError("Layer triggers are a Studio preview.")
            if isinstance(existing, str):
                existing = {"file": existing}
            existing = dict(existing or {})
            _fields(existing, {k: v for k, v in old.items() if k != "triggers"},
                    {k: v for k, v in edit.items() if k != "triggers"},
                    _spec("file", gain=("gain", _number)))
            return existing
        row["ambience_layers"] = _sequence(row.get("ambience_layers"), before.get("layers", []), after["layers"], layer)
    return row


def _plain(spec):
    def apply(row, before, after):
        row = dict(row or {})
        _fields(row, before, after, spec)
        return row
    return apply


def _sequence(raw, before, after, apply):
    """Board forms edit these rows by index and add at the end."""
    if raw is not None and not isinstance(raw, list):
        raise ValueError("This collection uses a format the Board cannot edit yet.")
    raw = raw or []
    if len(raw) != len(before):
        raise ValueError("The Board cannot map every authored row in this collection.")
    return [apply(raw[i] if i < len(raw) else {}, before[i] if i < len(before) else {}, edit)
            for i, edit in enumerate(after)]


def _aim(row, before, after):
    """One objective: its wording, when it shows, the fact that gates it, and
    the single reword Studio authors (``updates[0]``). Further authored
    updates in the source stay where they are."""
    special = {"update_fact", "update_text"}
    row = dict(row or {})
    _fields(row, {k: v for k, v in before.items() if k not in special},
            {k: v for k, v in after.items() if k not in special},
            _spec("name", "description", "when", "requires_fact"))
    if any(before.get(k) != after.get(k) for k in special):
        fact = str(after.get("update_fact") or "").strip()
        text = " ".join(str(after.get("update_text") or "").split())
        if bool(fact) != bool(text):
            raise ValueError("A reworded aim needs both the fact it waits on and its new wording.")
        rest = [u for u in (row.get("updates") or []) if isinstance(u, dict)][1:]
        head = [{"requires_fact": fact, "description": text}] if fact else []
        if head or rest:
            row["updates"] = head + rest
        else:
            row.pop("updates", None)
    return row


def _aims(raw, before, after):
    if raw is not None and not isinstance(raw, list):
        raise ValueError("This objective collection cannot be edited on the Board.")
    raw = raw or []
    originals = {row.get("origin"): row for row in before}
    if len(originals) != len(before) or any(
        type(index) is not int or not 0 <= index < len(raw) or not isinstance(raw[index], dict)
        for index in originals
    ):
        raise ValueError("The Board's objectives no longer match the source.")
    retained = [row["origin"] for row in after if row.get("origin") is not None]
    if len(set(retained)) != len(retained) or any(index not in originals for index in retained):
        raise ValueError("The draft has an unknown or duplicate objective.")
    apply = _aim
    pending = iter(apply(raw[index] if index is not None else {}, originals.get(index, {}), row)
                   for row in after for index in [row.get("origin")])
    revised = []
    for index, row in enumerate(raw):
        if index not in originals:
            revised.append(row)
        elif (replacement := next(pending, None)) is not None:
            revised.append(replacement)
    return revised + list(pending)


def _sheet(row, before, after):
    _fields(row, {k: before[k] for k in ("id", "name") if k in before},
            {k: after[k] for k in ("id", "name")}, _spec("id", "name"))
    if before and before["note"] != after["note"]:
        raise ValueError("Change the underlying character fields to update its generated summary.")
    old = {field["key"]: field["value"] for field in before.get("fields", [])}
    for field in after["fields"]:
        key, value = field["key"], field["value"]
        if key in ("id", "name") or old.get(key) == value:
            continue
        existing = row.get(key)
        convert = None
        if isinstance(existing, (list, dict, bool)):
            convert = json.loads
        elif isinstance(existing, int):
            convert = _integer
        elif isinstance(existing, float):
            convert = _number
        _set(row, key, value, convert)
    return row


def _item(row, before, after):
    special = {"read_sound", "take_sound", "clocks"}
    _fields(row, {k: v for k, v in before.items() if k not in special},
            {k: v for k, v in after.items() if k not in special},
            _spec("id", "name", "template_id", "at", "feature", "kind", "tucked", "text", "journal",
                  note=("found", None), discovers=("discovers", _csv), effect=("effect", json.loads),
                  abilities=("abilities", json.loads),
                  light=("light", lambda v: _integer(v) or None),
                  lit=("lit", lambda v: False if v is False else None),
                  kindles=("kindles", lambda v: True if v is True else None)))
    if before.get("clocks") != after.get("clocks") and "clocks" in after:
        row["clocks"] = after.get("clocks") or []
        if not row["clocks"]:
            row.pop("clocks", None)
    _sounds(row, before, after, {"read_sound": "read", "take_sound": "take"})
    return row


def _knife_block(after):
    """``knife: {revealed_by, ask: {ability, cost}, force: {ability, dc, cost, needs_refusal}}``.

    ``revealed_by`` is the talk topic whose reply makes him mention the knife;
    the ask and force routes stay shut until it has run (D-035).

    Costs are points of the route's own ability, written ``{Ability: n}`` like
    every other authored pool cost. Everything blank drops the block, which
    leaves the engine's old pair (free Insight ask, Finesse take).
    """
    def whole(value):
        text = str(value or "").strip()
        if not text:
            return 0
        try:
            return max(0, int(text))
        except ValueError:
            raise ValueError(f"{text!r} is not a whole number.") from None

    def route(raw, default):
        ability = str(raw.get("ability") or "").strip()
        out = {}
        if ability:
            out["ability"] = ability
        cost = whole(raw.get("cost"))
        if cost:
            out["cost"] = {ability or default: cost}
        dc = whole(raw.get("dc"))
        if dc:
            out["dc"] = dc
        if raw.get("needs_refusal"):
            out["needs_refusal"] = True
        return out

    ask = route({"ability": after.get("ask_ability"), "cost": after.get("ask_cost")}, "Insight")
    force = route({"ability": after.get("force_ability"), "cost": after.get("force_cost"),
                   "dc": after.get("force_dc"),
                   "needs_refusal": after.get("force_needs_refusal")}, "Finesse")
    block = {}
    revealed_by = str(after.get("revealed_by") or "").strip().lower()
    if revealed_by:
        block["revealed_by"] = revealed_by
    if ask:
        block["ask"] = ask
    if force:
        block["force"] = force
    return block


def _person(row, before, after):
    special = {"lines", "sounds", "plea_dc", "knife_dc", "clocks", "knife"}
    if before.get("knife") != after.get("knife") and isinstance(after.get("knife"), dict):
        block = _knife_block(after["knife"])
        if block:
            row["knife"] = block
        else:
            row.pop("knife", None)
    _fields(row, {k: v for k, v in before.items() if k not in special},
            {k: v for k, v in after.items() if k not in special},
            _spec("id", "name", "template_id", "personality", "motivations", "portrait", place=("location", None),
                  knowledge=("knowledge", _lines), relationships=("relationships", _lines),
                  reacts_to=("reacts_to", _csv)))
    if before.get("clocks") != after.get("clocks") and "clocks" in after:
        row["clocks"] = after.get("clocks") or []
        if not row["clocks"]:
            row.pop("clocks", None)
    for source in ("lines", "sounds"):
        raw = dict(row.get(source) or {})
        old = dict(before.get(source, []))
        new = dict(after[source])
        if source == "lines":
            old.update({key: before.get(key, "") for key in ("plea_dc", "knife_dc")})
            new.update({key: after[key] for key in ("plea_dc", "knife_dc")})
        for key in old.keys() | new.keys():
            if old.get(key) != new.get(key):
                convert = _sound if source == "sounds" else _integer if key.endswith("_dc") else None
                _set(raw, key, new.get(key), convert)
        if raw:
            row[source] = raw
    return row


def board_changes(current, before, after):
    posted = {}
    sections = {
        "places": ("locations", _place), "items": ("items", _item), "people": ("npcs", _person),
        "facts": ("facts", _plain(_spec("id", "text", gm_only=("kind", lambda on: "gm_secret" if on else "world"),
                                        known_by=("known_by", _csv)))),
        "threats": ("encounters", _plain(_spec("id", "name", "trigger", "note", place=("location", None),
                                              enemies=("enemies", json.loads), reward=("reward", json.loads)))),
        "sheets": ("party", _sheet),
    }
    session = {"file", "id", "source_yaml", "credit", "built_in"}
    skip = sections.keys() | session | {"aims"}
    _fields(posted, {k: v for k, v in before.items() if k not in skip},
            {k: v for k, v in after.items() if k not in skip},
            _spec("title", "description", "setup", "voice", "art", "ruleset",
                  starting=("starting_location", None), ending=("ending_location", None)))
    for field, label in (("title", "a title"), ("starting", "a starting location"), ("ruleset", "a ruleset")):
        if before[field] != after[field] and not after[field].strip():
            raise ValueError(f"Choose {label} before saving.")
    # Explicit blank scenario fields clear editable values on merge.
    for field in ("description", "setup", "voice", "art"):
        if before.get(field, "") != after.get(field, ""):
            posted[field] = after.get(field, "")
    before_credit = before.get("credit") if isinstance(before.get("credit"), dict) else {}
    after_credit = after.get("credit") if isinstance(after.get("credit"), dict) else {}
    if before_credit != after_credit:
        for key in ("designer", "author", "publisher", "developer"):
            value = str(after_credit.get(key) or "").strip()
            posted[key] = value
    if before.get("built_in") != after.get("built_in"):
        posted["built_in"] = bool(after.get("built_in"))
    for field, (dest, apply) in sections.items():
        if before[field] != after[field]:
            posted[dest] = _rows(current.get(dest), before[field], after[field], apply)
    if before["aims"] != after["aims"]:
        posted["objectives"] = _aims(current.get("objectives"), before["aims"], after["aims"])
    if posted.get("party") == []:
        raise ValueError("Keep at least one default character.")
    return posted


def apply_board(path, request):
    if path.read_bytes().decode("utf-8") != request["source"]:
        raise ValueError("This scenario changed on disk. Reload it before applying this draft.")
    current = read_document(str(path))
    if path.read_bytes().decode("utf-8") != request["source"]:
        raise ValueError("This scenario changed on disk. Reload it before applying this draft.")
    if current.get("built_in") and not request.get("dry") and not request.get("as_owner"):
        raise ValueError("Catalog scenario — make a copy to edit.")
    posted = board_changes(current, request["before"], request["after"])
    if request["dry"] or not posted:
        return check_document(_merge(current, posted))
    result = save_document(str(path), posted, expected_revision=document_revision(str(path), current),
                           expected_source=request["source"])
    if result["ok"]:
        result["revision"] = document_revision(str(path), result["document"])
        _pin_saved_version(result["document"])
    return result


def _pin_saved_version(document: dict) -> None:
    """Best-effort pin into Studio's campaign DB so Stats keeps authoring history."""
    try:
        from .state import StateStore
        import os
        roots = [
            os.environ.get("DM_DATA"),
            os.path.join(os.path.expanduser("~"), "Library", "Application Support", "DungeonMaster"),
            os.path.join(os.path.dirname(__file__), "..", "data"),
        ]
        scenario_id = str((document or {}).get("id") or "").strip()
        if not scenario_id:
            return
        for root in roots:
            if not root:
                continue
            db = os.path.join(os.path.abspath(root), "studio.sqlite")
            if not os.path.isfile(db):
                continue
            store = StateStore(db)
            try:
                store.upsert_scenario_version(scenario_id, document, source="save")
            finally:
                store.close()
            return
    except Exception:
        return


def main():
    parser = argparse.ArgumentParser(description="Apply Studio's Scenario Board projection.")
    parser.add_argument("--root", type=Path, default=paths.scenarios_dir())
    root = parser.parse_args().root.resolve()
    try:
        request = json.load(sys.stdin)
        path = (root / request["file"]).resolve()
        if path.parent != root or path.suffix not in (".yaml", ".yml"):
            raise ValueError("Choose a scenario from the local library.")
        json.dump(apply_board(path, request), sys.stdout)
    except (KeyError, OSError, TypeError, ValueError, RuntimeError) as err:
        raise SystemExit(str(err)) from None


if __name__ == "__main__":
    main()
