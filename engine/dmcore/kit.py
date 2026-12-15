"""Ruleset Kit: reusable templates for items, NPCs, enemies, puzzles, tokens,
and any custom libraries a ruleset declares (spells, species, …).

Scenarios hold *instances* (placement + local overrides). A ruleset Kit holds
*templates*. Promote is explicit; stamping copies a template into a scenario.
"""
from __future__ import annotations

import copy
import re
from typing import Any

from . import attacks as attacks_mod

# Scenario-linked built-ins (stamp / resolve). Rulesets may declare more.
BUILTIN_KINDS = ("items", "npcs", "enemies", "puzzles", "tokens")
KINDS = BUILTIN_KINDS  # backward-compatible alias
_RESERVED = frozenset({"kinds", "faces", "tables", "id", "name", "revision"})
_BUILTIN_LABELS = {
    "items": "Items",
    "npcs": "NPCs",
    "enemies": "Enemies",
    "puzzles": "Puzzles",
    "tokens": "Tokens",
}
_BUILTIN_EDITORS = {
    "items": "items",
    "npcs": "npcs",
    "enemies": "enemies",
    "puzzles": "puzzles",
    "tokens": "tokens",
}
_ID = re.compile(r"^[a-z0-9][a-z0-9-]{0,39}$")
_MAX_PER_KIND = 200
_MAX_KINDS = 32

_ITEM_KEYS = ("kind", "effect", "abilities", "light", "lit", "kindles", "notes", "text", "art")
_NPC_KEYS = (
    "personality", "motivations", "knowledge", "relationships", "reacts_to", "notes", "art",
)
_ENEMY_KEYS = (
    "hp", "max_hp", "ac", "to_hit", "damage", "resist", "vuln", "notes", "attack",
    "attack_table", "attacks", "attack_choice", "weak_points", "body_shot", "tier",
    "journal", "art",
)
_PUZZLE_KEYS = (
    "opens_with", "opens_with_feature", "requires_fact", "hint", "force",
    "force_label", "force_ability", "force_tag", "force_dc", "force_partial",
    "force_cost_ability", "force_cost", "force_fail", "force_partial_line",
    "force_success", "force_partial_damage", "force_fail_damage", "notes", "art",
    "elements",
)
_TOKEN_KEYS = ("plays", "effect", "notes", "type", "art")
_CARD_KEYS = ("type", "plays", "abilities", "notes", "text", "art")
_DICE_KEYS = ("sides", "faces", "plays", "abilities", "notes", "text", "art")
_GENERIC_KEYS = ("notes", "art", "text", "summary", "tags")
_ELEMENT_KINDS = ("action", "check", "item", "speak", "examine")
_KIND_KEYS = {
    "items": _ITEM_KEYS,
    "npcs": _NPC_KEYS,
    "enemies": _ENEMY_KEYS,
    "puzzles": _PUZZLE_KEYS,
    "tokens": _TOKEN_KEYS,
}


def empty_kit() -> dict[str, Any]:
    return {
        **{kind: {} for kind in BUILTIN_KINDS},
        "kinds": default_kinds(),
        "faces": {},
        "tables": {},
    }


_STORYTELLER_FIELDS = {
    "items": ("kind", "effect", "abilities", "notes", "text", "art"),
    "enemies": (
        "hp", "max_hp", "pool", "soak", "damage", "attacks", "attack_choice",
        "notes", "tier", "journal", "art",
    ),
}


def apply_engine_sheet(kit: dict[str, Any] | None, sheet: str | None) -> dict[str, Any]:
    """Kit field lists follow the engine. Storyteller has no light, AC, or to-hit."""
    if not isinstance(kit, dict):
        return empty_kit()
    fields = _STORYTELLER_FIELDS if sheet == "storyteller" else None
    if not fields:
        return kit
    kinds = []
    for row in kit.get("kinds") or []:
        if isinstance(row, dict) and row.get("id") in fields:
            kinds.append({**row, "fields": list(fields[row["id"]])})
        else:
            kinds.append(row)
    return {**kit, "kinds": kinds}


def default_kinds() -> list[dict[str, Any]]:
    return [
        {
            "id": kind,
            "label": _BUILTIN_LABELS[kind],
            "editor": _BUILTIN_EDITORS[kind],
            "fields": list(_KIND_KEYS.get(kind, _GENERIC_KEYS)),
            "builtin": True,
        }
        for kind in BUILTIN_KINDS
    ]


def slug(value: Any) -> str:
    text = re.sub(r"[^a-z0-9]+", "-", str(value or "").strip().lower())
    return text.strip("-")[:40]


def kind_ids(kit: dict | None) -> list[str]:
    """Ordered kind ids declared on a kit (builtins + custom)."""
    if not isinstance(kit, dict):
        return list(BUILTIN_KINDS)
    kinds = kit.get("kinds")
    if isinstance(kinds, list) and kinds:
        ids = []
        for row in kinds:
            if isinstance(row, dict):
                kid = slug(row.get("id") or "")
                if kid and kid not in ids:
                    ids.append(kid)
            elif isinstance(row, str):
                kid = slug(row)
                if kid and kid not in ids:
                    ids.append(kid)
        return ids or list(BUILTIN_KINDS)
    return list(BUILTIN_KINDS)


def normalize_kit(raw: Any) -> dict[str, Any]:
    """Return builtins + declared custom tables, kinds metadata, and faces."""
    out = empty_kit()
    if not isinstance(raw, dict):
        return out
    kinds = _normalize_kinds(raw)
    out["kinds"] = kinds
    allowed = {row["id"] for row in kinds}
    nested = raw.get("tables") if isinstance(raw.get("tables"), dict) else {}
    for kind in allowed:
        table = raw.get(kind)
        if not isinstance(table, dict):
            table = nested.get(kind) if isinstance(nested.get(kind), dict) else None
        if not isinstance(table, dict):
            if kind in BUILTIN_KINDS:
                out[kind] = {}
            else:
                out["tables"][kind] = {}
            continue
        bucket: dict[str, dict] = {}
        for key, row in table.items():
            entry = _normalize_entry(kind, key, row, fields=_fields_for(kinds, kind))
            if entry is None:
                continue
            if len(bucket) >= _MAX_PER_KIND:
                break
            bucket[entry["id"]] = entry
        if kind in BUILTIN_KINDS:
            out[kind] = bucket
        else:
            out["tables"][kind] = bucket
    faces = raw.get("faces")
    if isinstance(faces, dict):
        out["faces"] = _normalize_faces(faces, allowed)
    for kind, fields in (("cards", _CARD_KEYS), ("dice", _DICE_KEYS)):
        table = raw.get(kind)
        if not isinstance(table, dict):
            continue
        bucket: dict[str, dict] = {}
        for key, row in table.items():
            entry = _normalize_entry(kind, key, row, fields=fields)
            if entry is None:
                continue
            if len(bucket) >= _MAX_PER_KIND:
                break
            bucket[entry["id"]] = entry
        out[kind] = bucket
    return out


def _fields_for(kinds: list[dict], kind: str) -> tuple[str, ...]:
    for row in kinds:
        if row.get("id") == kind:
            fields = row.get("fields")
            if isinstance(fields, list) and fields:
                return tuple(str(f) for f in fields if str(f).strip())
    return _KIND_KEYS.get(kind, _GENERIC_KEYS)


def _normalize_kinds(raw: dict) -> list[dict[str, Any]]:
    declared = raw.get("kinds")
    rows: list[dict[str, Any]] = []
    seen: set[str] = set()
    if isinstance(declared, list):
        for item in declared:
            spec = _kind_spec(item)
            if spec is None or spec["id"] in seen:
                continue
            seen.add(spec["id"])
            rows.append(spec)
            if len(rows) >= _MAX_KINDS:
                break
    # Infer custom libraries present as top-level or tables maps.
    nested = raw.get("tables") if isinstance(raw.get("tables"), dict) else {}
    candidates = []
    for key, value in raw.items():
        if key in _RESERVED or key in seen:
            continue
        if isinstance(value, dict):
            candidates.append(key)
    for key, value in nested.items():
        if key in seen or key in _RESERVED:
            continue
        if isinstance(value, dict):
            candidates.append(key)
    for key in candidates:
        kid = slug(key)
        if not kid or kid in seen or not _ID.match(kid):
            continue
        seen.add(kid)
        rows.append(_kind_spec({"id": kid, "label": kid.replace("-", " ").title()}) or {
            "id": kid,
            "label": kid.replace("-", " ").title(),
            "editor": "generic" if kid not in BUILTIN_KINDS else _BUILTIN_EDITORS[kid],
            "fields": list(_KIND_KEYS.get(kid, _GENERIC_KEYS)),
            "builtin": kid in BUILTIN_KINDS,
        })
        if len(rows) >= _MAX_KINDS:
            break
    if not rows:
        return default_kinds()
    # Built-ins always remain available; customs append after.
    have = {row["id"] for row in rows}
    builtins = [spec for spec in default_kinds() if spec["id"] not in have]
    customs = [row for row in rows if row["id"] not in BUILTIN_KINDS]
    declared_builtins = [row for row in rows if row["id"] in BUILTIN_KINDS]
    # Prefer explicit builtin specs, then any missing defaults, then customs.
    ordered = declared_builtins + builtins + customs
    deduped: list[dict[str, Any]] = []
    seen_ids: set[str] = set()
    for row in ordered:
        if row["id"] in seen_ids:
            continue
        seen_ids.add(row["id"])
        deduped.append(row)
    return deduped[:_MAX_KINDS]


def _kind_spec(raw: Any) -> dict[str, Any] | None:
    if isinstance(raw, str):
        kid = slug(raw)
        if not kid or not _ID.match(kid):
            return None
        builtin = kid in BUILTIN_KINDS
        return {
            "id": kid,
            "label": _BUILTIN_LABELS.get(kid) or kid.replace("-", " ").title(),
            "editor": _BUILTIN_EDITORS.get(kid, "generic"),
            "fields": list(_KIND_KEYS.get(kid, _GENERIC_KEYS)),
            "builtin": builtin,
        }
    if not isinstance(raw, dict):
        return None
    kid = slug(raw.get("id") or raw.get("kind") or "")
    if not kid or not _ID.match(kid):
        return None
    builtin = kid in BUILTIN_KINDS
    editor = str(raw.get("editor") or "").strip().lower()
    if editor not in ("items", "npcs", "enemies", "puzzles", "tokens", "generic"):
        editor = _BUILTIN_EDITORS.get(kid, "generic")
    fields_raw = raw.get("fields")
    if isinstance(fields_raw, list) and fields_raw:
        fields = [slug(f).replace("-", "_") or str(f) for f in fields_raw][:24]
        fields = [f for f in fields if f][:24]
    else:
        fields = list(_KIND_KEYS.get(kid, _GENERIC_KEYS))
    label = str(raw.get("label") or _BUILTIN_LABELS.get(kid) or kid.replace("-", " ").title())[:40]
    return {
        "id": kid,
        "label": label,
        "editor": editor,
        "fields": fields,
        "builtin": builtin or bool(raw.get("builtin")),
    }


def _normalize_faces(raw: dict, allowed: set[str] | None = None) -> dict[str, dict]:
    out: dict[str, dict] = {}
    allowed = allowed or set(BUILTIN_KINDS)
    for key, face in raw.items():
        if not isinstance(face, dict):
            continue
        face_id = slug(face.get("id") or key)
        kind = str(face.get("kind") or face_id or "").strip().lower()
        if kind not in allowed and kind not in BUILTIN_KINDS:
            # Still allow a face for a newly declared kind id.
            if not kind or not _ID.match(kind):
                continue
        if not face_id or not _ID.match(face_id):
            continue
        try:
            width = float(face.get("w") or 240)
            height = float(face.get("h") or 336)
        except (TypeError, ValueError):
            width, height = 240.0, 336.0
        slots = []
        for row in face.get("slots") or []:
            if not isinstance(row, dict):
                continue
            slot_id = slug(row.get("id") or row.get("label") or "")
            if not slot_id:
                continue
            try:
                slots.append({
                    "id": slot_id[:40],
                    "label": str(row.get("label") or slot_id)[:40],
                    "bind": str(row.get("bind") or "name")[:80],
                    "x": min(0.95, max(0.0, float(row.get("x") or 0))),
                    "y": min(0.95, max(0.0, float(row.get("y") or 0))),
                    "w": min(1.0, max(0.05, float(row.get("w") or 0.2))),
                    "h": min(1.0, max(0.04, float(row.get("h") or 0.08))),
                })
            except (TypeError, ValueError):
                continue
            if len(slots) >= 24:
                break
        out[face_id] = {
            "id": face_id,
            "kind": kind,
            "label": str(face.get("label") or kind)[:60],
            "w": min(480.0, max(120.0, width)),
            "h": min(640.0, max(160.0, height)),
            "slots": slots,
        }
        if len(out) >= 32:
            break
    return out


def table_for(kit: dict | None, kind: str) -> dict | None:
    if not isinstance(kit, dict):
        return None
    kid = slug(kind)
    if kid in BUILTIN_KINDS:
        table = kit.get(kid)
        return table if isinstance(table, dict) else {}
    nested = kit.get("tables")
    if isinstance(nested, dict) and isinstance(nested.get(kid), dict):
        return nested[kid]
    table = kit.get(kid)
    return table if isinstance(table, dict) else None


def lookup(kit: dict | None, kind: str, template_id: str) -> dict | None:
    if not isinstance(kit, dict):
        return None
    kid = slug(kind)
    if kid not in kind_ids(kit):
        return None
    table = table_for(kit, kid)
    if not isinstance(table, dict):
        return None
    key = str(template_id or "").strip().lower()
    row = table.get(key)
    return dict(row) if isinstance(row, dict) else None


def promote_entry(kit: dict | None, kind: str, entry: dict) -> dict:
    """Upsert one template into ``kit[kind]`` and return a normalized kit."""
    base = normalize_kit(kit)
    kid = slug(kind)
    allowed = kind_ids(base)
    if kid not in allowed or not isinstance(entry, dict):
        return base
    row = _normalize_entry(
        kid, entry.get("id") or entry.get("name"), entry,
        fields=_fields_for(base.get("kinds") or default_kinds(), kid),
    )
    if row is None:
        raise ValueError(f"kit {kid} entry needs a valid id and name")
    bucket = base.get(kid)
    if not isinstance(bucket, dict):
        bucket = {}
        base[kid] = bucket
    if row["id"] not in bucket and len(bucket) >= _MAX_PER_KIND:
        raise ValueError(f"kit {kid} is full ({_MAX_PER_KIND} templates)")
    bucket[row["id"]] = row
    if kid not in BUILTIN_KINDS:
        tables = base.setdefault("tables", {})
        if isinstance(tables, dict):
            tables[kid] = bucket
    return base


def merge_template(instance: dict, template: dict) -> dict:
    """Fill blanks on ``instance`` from ``template``. Instance values win."""
    if not isinstance(instance, dict):
        instance = {}
    if not isinstance(template, dict):
        return dict(instance)
    out = copy.deepcopy(template)
    # The instance keeps its own identity (or the scenario's derived one);
    # the template's id is recorded as template_id below.
    out.pop("id", None)
    for key, value in instance.items():
        if key == "id" and value:
            out["id"] = value
            continue
        if _blank(value):
            continue
        out[key] = copy.deepcopy(value)
    tid = str(template.get("id") or "").strip()
    if tid:
        out["template_id"] = tid
    return out


def resolve_scenario_tables(data: dict, kit: dict | None) -> dict:
    """Return a copy of scenario ``data`` with ``template_id`` rows filled from kit."""
    if not isinstance(data, dict):
        return {}
    out = copy.deepcopy(data)
    kit = normalize_kit(kit)
    for table_key, kind in (("items", "items"), ("npcs", "npcs")):
        rows = out.get(table_key)
        if not isinstance(rows, list):
            continue
        filled = []
        for row in rows:
            if not isinstance(row, dict):
                filled.append(row)
                continue
            tid = str(row.get("template_id") or "").strip()
            template = lookup(kit, kind, tid) if tid else None
            filled.append(merge_template(row, template) if template else row)
        out[table_key] = filled
    encounters = out.get("encounters")
    if isinstance(encounters, list):
        for enc in encounters:
            if not isinstance(enc, dict):
                continue
            enemies = enc.get("enemies")
            if not isinstance(enemies, list):
                continue
            enc["enemies"] = [
                merge_template(enemy, lookup(kit, "enemies", str(enemy.get("template_id") or "").strip()))
                if isinstance(enemy, dict) and str(enemy.get("template_id") or "").strip()
                   and lookup(kit, "enemies", str(enemy.get("template_id") or "").strip())
                else enemy
                for enemy in enemies
            ]
    return out


def _normalize_entry(
    kind: str,
    key: Any,
    row: Any,
    fields: tuple[str, ...] | None = None,
) -> dict | None:
    if not isinstance(row, dict):
        return None
    entry_id = slug(row.get("id") or key)
    if not entry_id or not _ID.match(entry_id):
        return None
    name = str(row.get("name") or "").strip()[:80]
    if not name:
        return None
    entry: dict[str, Any] = {"id": entry_id, "name": name}
    allowed = set(fields if fields is not None else _KIND_KEYS.get(kind, _GENERIC_KEYS))
    for field, value in row.items():
        if field in ("id", "name"):
            continue
        if field in allowed:
            entry[field] = _coerce(kind, field, value)
        elif field == "notes":
            entry["notes"] = str(value or "")[:500]
        elif field not in ("template_id",):
            # Preserve unknown extras without inventing schema.
            entry[field] = copy.deepcopy(value)
    return entry


def _play_row(play: dict) -> dict:
    """A token or card play. A versioned effect stays a map; prose stays text."""
    row: dict[str, Any] = {"name": str(play.get("name") or "")[:80]}
    cost = play.get("cost")
    if isinstance(cost, dict):
        if "resource" in cost:
            kept: dict[str, Any] = {"resource": str(cost.get("resource") or "")[:64]}
            amount = cost.get("amount")
            if isinstance(amount, int) and not isinstance(amount, bool):
                kept["amount"] = amount
            row["cost"] = kept
        else:
            row["cost"] = copy.deepcopy(cost)
    else:
        row["cost"] = str(cost or "")[:80]
    effect = play.get("effect")
    if isinstance(effect, dict) and effect.get("operation") is not None and effect.get("kind") is None:
        kept = {
            "operation": str(effect.get("operation") or "")[:32],
            "target": str(effect.get("target") or "")[:64],
            "parameters": dict(effect["parameters"]) if isinstance(effect.get("parameters"), dict) else {},
        }
        amount = effect.get("amount")
        if isinstance(amount, int) and not isinstance(amount, bool):
            kept["amount"] = amount
        row["effect"] = kept
    elif isinstance(effect, dict) and effect.get("kind") is not None:
        row["effect"] = {"kind": str(effect.get("kind") or "")[:32]}
    elif isinstance(effect, dict):
        row["effect"] = copy.deepcopy(effect)
    else:
        row["effect"] = str(effect or "")[:200]
    for key in ("timing", "target", "zone"):
        text = str(play.get(key) or "").strip()
        if text:
            row[key] = text[:32]
    return row


def _coerce(kind: str, field: str, value: Any) -> Any:
    if field == "abilities":
        return _normalize_abilities(value)
    if field in ("knowledge", "relationships", "reacts_to"):
        if isinstance(value, list):
            return [str(v) for v in value][:40]
        if isinstance(value, str) and value.strip():
            return [line.strip() for line in value.splitlines() if line.strip()][:40]
        return []
    if field == "plays":
        if not isinstance(value, list):
            return []
        plays = []
        for play in value[:20]:
            if isinstance(play, dict):
                plays.append(_play_row(play))
        return plays
    if field == "elements":
        if not isinstance(value, list):
            return []
        elements = []
        seen = set()
        for raw in value[:24]:
            if not isinstance(raw, dict):
                continue
            eid = slug(raw.get("id") or raw.get("label") or f"step-{len(elements) + 1}")
            if not eid or eid in seen:
                eid = f"step-{len(elements) + 1}"
            seen.add(eid)
            kind_name = str(raw.get("kind") or "action").strip().lower()
            if kind_name not in _ELEMENT_KINDS:
                kind_name = "action"
            elements.append({
                "id": eid[:40],
                "label": str(raw.get("label") or "")[:80],
                "kind": kind_name,
                "detail": str(raw.get("detail") or "")[:160],
                "on_success": str(raw.get("on_success") or "")[:160],
                "on_fail": str(raw.get("on_fail") or "")[:160],
            })
        return elements
    if field == "art":
        text = str(value or "").strip()
        if not text or len(text) > 240 or "/" in text or "\\" in text:
            return ""
        if "|" in text:
            owner, name = text.split("|", 1)
            owner, name = owner.strip(), name.strip()
            if not owner or not name or "|" in name:
                return ""
            return f"{owner}|{name}"
        return text[:80]
    if field in ("resist", "vuln"):
        return _normalize_tag_map(value)
    if field == "attack_table":
        return _normalize_attack_table(value)
    if field == "attacks":
        return attacks_mod.normalize_attacks(value)
    if field == "attack_choice":
        return attacks_mod.normalize_choice(value)
    if field == "weak_points":
        return _normalize_weak_points(value)
    if field == "body_shot":
        text = str(value or "").strip().lower()
        return text if text in ("glance", "full") else ""
    if field in ("hp", "max_hp", "ac", "to_hit", "light", "pool", "soak"):
        try:
            return int(value)
        except (TypeError, ValueError):
            return 0
    if field == "force":
        return bool(value)
    if field == "lit":
        return str(value).strip().lower() not in ("false", "0", "no", "off", "")
    if field == "kindles":
        return str(value).strip().lower() in ("true", "1", "yes", "on")
    if isinstance(value, str):
        return value[:500]
    return copy.deepcopy(value)


def _normalize_tag_map(value: Any) -> dict[str, int]:
    out: dict[str, int] = {}
    if isinstance(value, dict):
        items = list(value.items())
    elif isinstance(value, str):
        items = []
        for line in value.splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            if ":" in line:
                key, raw = line.split(":", 1)
            else:
                parts = line.split()
                if len(parts) < 2:
                    continue
                key, raw = parts[0], parts[1]
            items.append((key, raw))
    else:
        return out
    for key, raw in items[:20]:
        try:
            out[str(key).strip()[:32]] = int(raw)
        except (TypeError, ValueError):
            continue
    return out


def _normalize_attack_table(value: Any) -> list[dict]:
    if not isinstance(value, list):
        return []
    rows = []
    for row in value[:24]:
        if not isinstance(row, dict):
            continue
        entry = {
            "band": str(row.get("band") or "")[:40],
            "name": str(row.get("name") or "")[:80],
            "damage": str(row.get("damage") or "")[:40],
            "line": str(row.get("line") or "")[:240],
        }
        if row.get("sanity") is not None:
            entry["sanity"] = _safe_int(row.get("sanity"), 0)
        if entry["band"] or entry["name"] or entry["damage"]:
            rows.append(entry)
    return rows


def _normalize_weak_points(value: Any) -> list[dict]:
    if not isinstance(value, list):
        return []
    rows = []
    seen = set()
    for row in value[:16]:
        if not isinstance(row, dict):
            continue
        wid = slug(row.get("id") or row.get("name") or f"mark-{len(rows) + 1}")
        if not wid or wid in seen:
            wid = f"mark-{len(rows) + 1}"
        seen.add(wid)
        entry: dict[str, Any] = {
            "id": wid[:40],
            "name": str(row.get("name") or wid)[:80],
            "hint": str(row.get("hint") or "")[:240],
            "ac_mod": _safe_int(row.get("ac_mod"), 0),
        }
        vuln = _normalize_tag_map(row.get("vuln"))
        if vuln:
            entry["vuln"] = vuln
        if isinstance(row.get("on_hit"), dict):
            entry["on_hit"] = copy.deepcopy(row.get("on_hit"))
        if row.get("damage_bonus") is not None:
            entry["damage_bonus"] = _safe_int(row.get("damage_bonus"), 0)
        rows.append(entry)
    return rows


def _normalize_abilities(value: Any) -> list:
    """Keep Dicebound ability objects (cost/check/effect) and plain name lists."""
    if isinstance(value, str) and value.strip():
        return [line.strip() for line in value.splitlines() if line.strip()][:40]
    if not isinstance(value, list):
        return []
    out: list[Any] = []
    for row in value[:40]:
        if isinstance(row, str):
            text = row.strip()
            if text:
                out.append(text[:120])
            continue
        if not isinstance(row, dict):
            continue
        ability: dict[str, Any] = {
            "name": str(row.get("name") or "")[:80],
        }
        # A printed label is not the id the table calls.
        label = str(row.get("label") or "").strip()[:80]
        if label:
            ability["label"] = label
        cost = row.get("cost")
        if isinstance(cost, dict) and "resource" in cost:
            amount = cost.get("amount")
            kept = {"resource": str(cost.get("resource") or "")[:64]}
            if isinstance(amount, int) and not isinstance(amount, bool):
                kept["amount"] = amount
            ability["cost"] = kept
        elif isinstance(cost, dict):
            cleaned = {}
            for key, amount in list(cost.items())[:12]:
                try:
                    cleaned[str(key)[:32]] = int(amount)
                except (TypeError, ValueError):
                    continue
            if cleaned:
                ability["cost"] = cleaned
        elif isinstance(cost, str) and cost.strip():
            ability["cost"] = cost.strip()[:80]
        check = row.get("check")
        if isinstance(check, dict):
            ability["check"] = {
                "ability": str(check.get("ability") or "")[:40],
                "dc": _safe_int(check.get("dc"), 10),
                "partial": _safe_int(check.get("partial"), 0),
                "tag": str(check.get("tag") or "")[:40],
            }
        for key in ("effect", "partial_effect", "fail_effect"):
            effect = row.get(key)
            if isinstance(effect, dict):
                ability[key] = copy.deepcopy(effect)
            elif isinstance(effect, str) and effect.strip():
                ability[key] = effect.strip()[:200]
        for key in ("timing", "target", "zone"):
            text = str(row.get(key) or "").strip()
            if text:
                ability[key] = text[:32]
        out.append(ability)
    return out


def _safe_int(value: Any, default: int = 0) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


def _blank(value: Any) -> bool:
    if value is None:
        return True
    if isinstance(value, str) and not value.strip():
        return True
    if isinstance(value, (list, dict)) and not value:
        return True
    return False
