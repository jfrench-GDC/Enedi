"""Merge the native Board's editable projection into the authoritative document."""

import argparse
import json
import sys
from pathlib import Path

from .author import _merge, check_document, document_revision, read_document, save_document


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
    special = {"check", "prose", "fail_sound", "partial_sound", "open_sound"}
    _fields(row, {k: v for k, v in before.items() if k not in special},
            {k: v for k, v in after.items() if k not in special},
            _spec("id", "name", "text", "hidden", words=("words", _csv)))
    for key, spec in [("check", _spec("ability", "tag", dc=("dc", _integer), partial=("partial", _integer))),
                      ("prose", _spec("fail", "partial", "open"))]:
        if before.get(key) != after.get(key):
            nested = dict(row.get(key) or {})
            _fields(nested, before.get(key, {}), after[key], spec)
            if nested:
                row[key] = nested
            else:
                row.pop(key, None)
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


def _place(row, before, after):
    special = {"features", "clock", "layers", "doors", "ambience_triggers", "exits"}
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
            _fields(existing, old, edit, _spec("to", "locked", opens_with=("opens_with", None)))
            return existing
        row["doors"] = _rows(row.get("doors"), before.get("doors", []), after["doors"], door, "to")
    if before.get("clock", []) != after["clock"]:
        row["clock"] = _sequence(row.get("clock"), before.get("clock", []), after["clock"],
                                 _plain(_spec("text", "encounter", verb=("do", None),
                                              after_round=("after_round", _integer))))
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
    apply = _plain(_spec("name", "description", "when"))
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
    special = {"read_sound": "read", "take_sound": "take"}
    _fields(row, {k: v for k, v in before.items() if k not in special},
            {k: v for k, v in after.items() if k not in special},
            _spec("id", "name", "at", "feature", "kind", "tucked", "text", "journal",
                  note=("found", None), discovers=("discovers", _csv), effect=("effect", json.loads),
                  abilities=("abilities", json.loads)))
    _sounds(row, before, after, special)
    return row


def _person(row, before, after):
    special = {"lines", "sounds", "plea_dc", "knife_dc"}
    _fields(row, {k: v for k, v in before.items() if k not in special},
            {k: v for k, v in after.items() if k not in special},
            _spec("id", "name", "personality", "motivations", "portrait", place=("location", None),
                  knowledge=("knowledge", _lines), relationships=("relationships", _lines),
                  reacts_to=("reacts_to", _csv)))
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
        "facts": ("facts", _plain(_spec("id", "text", gm_only=("kind", lambda on: "gm_secret" if on else "fact"),
                                        known_by=("known_by", _csv)))),
        "threats": ("encounters", _plain(_spec("id", "name", "trigger", "note", place=("location", None),
                                              enemies=("enemies", json.loads), reward=("reward", json.loads)))),
        "sheets": ("party", _sheet),
    }
    session = {"file", "art", "id"}
    skip = sections.keys() | session | {"aims"}
    _fields(posted, {k: v for k, v in before.items() if k not in skip},
            {k: v for k, v in after.items() if k not in skip},
            _spec("title", "description", "setup", "voice", "ruleset", starting=("starting_location", None)))
    for field, label in (("title", "a title"), ("starting", "a starting location"), ("ruleset", "a ruleset")):
        if before[field] != after[field] and not after[field].strip():
            raise ValueError(f"Choose {label} before saving.")
    # Explicit blank scenario fields clear editable values on merge.
    for field in ("description", "setup", "voice"):
        if before[field] != after[field]:
            posted[field] = after[field]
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
    posted = board_changes(current, request["before"], request["after"])
    if request["dry"] or not posted:
        return check_document(_merge(current, posted))
    result = save_document(str(path), posted, expected_revision=document_revision(str(path), current),
                           expected_source=request["source"])
    if result["ok"]:
        result["revision"] = document_revision(str(path), result["document"])
    return result


def main():
    parser = argparse.ArgumentParser(description="Apply Studio's Scenario Board projection.")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1] / "scenarios")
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
