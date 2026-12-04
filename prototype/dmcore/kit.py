"""Ruleset Kit: reusable templates for items, NPCs, enemies, puzzles, and tokens.

Scenarios hold *instances* (placement + local overrides). A ruleset Kit holds
*templates*. Promote is explicit; stamping copies a template into a scenario.
"""
from __future__ import annotations

import copy
import re
from typing import Any

KINDS = ("items", "npcs", "enemies", "puzzles", "tokens")
_ID = re.compile(r"^[a-z0-9][a-z0-9-]{0,39}$")
_MAX_PER_KIND = 200

_ITEM_KEYS = ("kind", "effect", "abilities", "light", "notes", "text", "art")
_NPC_KEYS = (
    "personality", "motivations", "knowledge", "relationships", "reacts_to", "notes", "art",
)
_ENEMY_KEYS = (
    "hp", "max_hp", "ac", "to_hit", "damage", "resist", "notes", "attack", "tier", "art",
)
_PUZZLE_KEYS = (
    "opens_with", "opens_with_feature", "requires_fact", "hint", "force",
    "force_label", "force_ability", "force_tag", "force_dc", "force_partial",
    "force_cost_ability", "force_cost", "force_fail", "force_partial_line",
    "force_success", "force_partial_damage", "force_fail_damage", "notes", "art",
    "elements",
)
_TOKEN_KEYS = ("plays", "effect", "notes", "type", "art")
_ELEMENT_KINDS = ("action", "check", "item", "speak", "examine")
_KIND_KEYS = {
    "items": _ITEM_KEYS,
    "npcs": _NPC_KEYS,
    "enemies": _ENEMY_KEYS,
    "puzzles": _PUZZLE_KEYS,
    "tokens": _TOKEN_KEYS,
}


def empty_kit() -> dict[str, dict]:
    return {kind: {} for kind in KINDS}


def slug(value: Any) -> str:
    text = re.sub(r"[^a-z0-9]+", "-", str(value or "").strip().lower())
    return text.strip("-")[:40]


def normalize_kit(raw: Any) -> dict[str, dict]:
    """Always return ``{kind: {id: entry}}`` for every kit kind."""
    out = empty_kit()
    if not isinstance(raw, dict):
        return out
    for kind in KINDS:
        table = raw.get(kind)
        if not isinstance(table, dict):
            continue
        for key, row in table.items():
            entry = _normalize_entry(kind, key, row)
            if entry is None:
                continue
            if len(out[kind]) >= _MAX_PER_KIND:
                break
            out[kind][entry["id"]] = entry
    return out


def lookup(kit: dict | None, kind: str, template_id: str) -> dict | None:
    if kind not in KINDS or not isinstance(kit, dict):
        return None
    table = kit.get(kind)
    if not isinstance(table, dict):
        return None
    key = str(template_id or "").strip().lower()
    row = table.get(key)
    return dict(row) if isinstance(row, dict) else None


def promote_entry(kit: dict | None, kind: str, entry: dict) -> dict:
    """Upsert one template into ``kit[kind]`` and return a normalized kit."""
    base = normalize_kit(kit)
    if kind not in KINDS or not isinstance(entry, dict):
        return base
    row = _normalize_entry(kind, entry.get("id") or entry.get("name"), entry)
    if row is None:
        raise ValueError(f"kit {kind} entry needs a valid id and name")
    if row["id"] not in base[kind] and len(base[kind]) >= _MAX_PER_KIND:
        raise ValueError(f"kit {kind} is full ({_MAX_PER_KIND} templates)")
    base[kind][row["id"]] = row
    return base


def merge_template(instance: dict, template: dict) -> dict:
    """Fill blanks on ``instance`` from ``template``. Instance values win."""
    if not isinstance(instance, dict):
        instance = {}
    if not isinstance(template, dict):
        return dict(instance)
    out = copy.deepcopy(template)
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


def _normalize_entry(kind: str, key: Any, row: Any) -> dict | None:
    if not isinstance(row, dict):
        return None
    entry_id = slug(row.get("id") or key)
    if not entry_id or not _ID.match(entry_id):
        return None
    name = str(row.get("name") or "").strip()[:80]
    if not name:
        return None
    entry: dict[str, Any] = {"id": entry_id, "name": name}
    allowed = set(_KIND_KEYS.get(kind, ()))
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


def _coerce(kind: str, field: str, value: Any) -> Any:
    if field in ("abilities", "knowledge", "relationships", "reacts_to"):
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
            if not isinstance(play, dict):
                continue
            plays.append({
                "name": str(play.get("name") or "")[:80],
                "cost": str(play.get("cost") or "")[:80],
                "effect": str(play.get("effect") or "")[:200],
            })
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
    if field == "resist" and isinstance(value, dict):
        out = {}
        for k, v in list(value.items())[:20]:
            try:
                out[str(k)[:32]] = int(v)
            except (TypeError, ValueError):
                continue
        return out
    if field in ("hp", "max_hp", "ac", "to_hit", "light"):
        try:
            return int(value)
        except (TypeError, ValueError):
            return 0
    if field == "force":
        return bool(value)
    if isinstance(value, str):
        return value[:500]
    return copy.deepcopy(value)


def _blank(value: Any) -> bool:
    if value is None:
        return True
    if isinstance(value, str) and not value.strip():
        return True
    if isinstance(value, (list, dict)) and not value:
        return True
    return False
