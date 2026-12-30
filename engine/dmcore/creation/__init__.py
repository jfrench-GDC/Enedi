"""Character creation for every ruleset: the builder's rules and the premade cast.

Each ruleset family has a creation template (``dmcore/creation/<template>.py``)
with two parts:

* ``schema(profile)`` — the sheet the builder shows: sections of fields, rated
  traits with their ranges, picks, lists, and the derived values the rules work
  out. Studio and the web player draw the builder and the premade previews from it.
* ``check(profile, draft, roll)`` — the ruleset's creation rules. It fills in
  derived values (Call of Cthulhu HP from CON and SIZ, Fate stress boxes from
  Physique and Will, V20 Humanity from the Virtues …), spends the budgets, and
  says what is still wrong. The server is the only place these rules run.

A *draft* is the party-member shape scenarios already use (``name``,
``characteristics``, ``skills`` …). A checked draft is a full member that
:func:`apply` lays onto a player character.

Premade characters ship per ruleset in ``catalog_characters/<ruleset>.json`` as
drafts (the player's choices only); every derived number comes from ``check``,
so a premade can never disagree with its rules. A ruleset file saved from the
rules editor may add its own under ``characters``.
"""
from __future__ import annotations

import json
import random
import re
import secrets
from copy import deepcopy
from pathlib import Path
from typing import Any, Callable

CATALOG = Path(__file__).resolve().parent.parent / "catalog_characters"

# Runtime state a character choice never touches (where they stand, what they
# carry, what they know).
RUNTIME_KEYS = frozenset({"quorum_free_challenge", "quorum_free_propose_used"})


def sheet_keys() -> tuple[str, ...]:
    """Every sheet key a character choice replaces on a player character."""
    from ..scenario import CREATION_KEYS, pc_sheet_data
    keys = tuple(k for k in pc_sheet_data({}) if k not in RUNTIME_KEYS) + tuple(CREATION_KEYS)
    # Custom maps are copied only when a member has them, so an empty sheet
    # does not list them. A choice still has to replace or clear them.
    return keys + tuple(key for key in ("fields", "tracks") if key not in keys)


class Result:
    """What a creation check found: the finished sheet, the budgets, what is wrong."""

    def __init__(self, draft: dict):
        self.sheet: dict[str, Any] = deepcopy(draft) if isinstance(draft, dict) else {}
        self.issues: list[str] = []
        self.budgets: list[dict] = []

    def issue(self, text: str) -> None:
        if text not in self.issues:
            self.issues.append(text)

    def budget(self, label: str, used: int | float, total: int | float, *, section: str = "") -> None:
        used_n, total_n = _num(used), _num(total)
        self.budgets.append({"label": label, "used": used_n, "total": total_n, "section": section})
        if used_n > total_n:
            self.issue(f"{label}: {_fmt(used_n)} spent of {_fmt(total_n)}.")
        elif used_n < total_n:
            self.issue(f"{label}: {_fmt(total_n - used_n)} still to spend.")

    def to_dict(self) -> dict:
        return {"ok": not self.issues, "sheet": self.sheet, "issues": list(self.issues),
                "budgets": list(self.budgets)}


def _num(value) -> int | float:
    try:
        number = float(value)
    except (TypeError, ValueError):
        return 0
    return int(number) if number == int(number) else number


def _fmt(value) -> str:
    return str(int(value)) if float(value) == int(value) else f"{value:g}"


# --------------------------------------------------------------------------- #
# Helpers the family templates share.
# --------------------------------------------------------------------------- #

def as_int(value, default: int = 0) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


def ratings(sheet: dict, key: str) -> dict[str, int]:
    raw = sheet.get(key)
    if not isinstance(raw, dict):
        return {}
    return {str(k): as_int(v) for k, v in raw.items() if str(k).strip()}


def text_list(sheet: dict, key: str) -> list[str]:
    raw = sheet.get(key)
    if isinstance(raw, str):
        raw = [line for line in raw.splitlines()]
    if not isinstance(raw, list):
        return []
    out = []
    for item in raw:
        if isinstance(item, dict):
            item = item.get("name") or item.get("text") or ""
        line = str(item or "").strip()
        if line:
            out.append(line)
    return out


def need_name(result: Result, noun: str = "character") -> None:
    if not str(result.sheet.get("name") or "").strip():
        result.issue(f"Name your {noun}.")


def option(id_: str, label: str | None = None, help_: str = "", **extra) -> dict:
    row = {"id": id_, "label": label or id_}
    if help_:
        row["help"] = help_
    row.update(extra)
    return row


def field(key: str, label: str, kind: str = "text", **extra) -> dict:
    row = {"key": key, "label": label, "type": kind}
    row.update(extra)
    return row


def identity(*extra: dict, noun: str = "Character", concept: bool = True) -> dict:
    fields = [field("name", "Name", placeholder=f"Your {noun.lower()}'s name")]
    if concept:
        fields.append(field("concept", "Concept", placeholder="Who they are in a line"))
    fields.extend(extra)
    fields.append(field("background", "Background", "longtext", placeholder="Where they come from and why they are here"))
    fields.append(field("look", "Look", "longtext", placeholder="What people notice first"))
    return {"id": "identity", "title": noun, "kind": "fields", "fields": fields}


def lineage(profile: dict) -> set[str]:
    """The ruleset's id and, for a copy, the catalog ruleset it was copied from."""
    return {str(profile.get(key) or "") for key in ("id", "forked_from")} - {""}


def creation_rules(profile: dict) -> dict:
    """Profile overrides for creation budgets (``creation`` or ``rules.creation``)."""
    own = profile.get("creation") if isinstance(profile.get("creation"), dict) else {}
    tuned = (profile.get("rules") or {}).get("creation")
    merged = dict(tuned) if isinstance(tuned, dict) else {}
    merged.update(own)
    return merged


def check_choice(result: Result, key: str, options: list[dict], label: str) -> dict | None:
    value = str(result.sheet.get(key) or "").strip()
    noun = label.lower()
    article = "an" if noun[:1] in "aeiou" else "a"
    if not value:
        result.issue(f"Choose {article} {noun}.")
        return None
    found = next((o for o in options if o["id"] == value), None)
    if found is None:
        result.issue(f"{value} is not {article} {noun} in these rules.")
    else:
        result.sheet[key] = value
    return found


def check_ratings(result: Result, key: str, names: list[str], low: int, high: int, label: str) -> dict[str, int]:
    rated = ratings(result.sheet, key)
    for name in rated:
        if name not in names:
            result.issue(f"{name} is not one of the {label.lower()}.")
    for name in names:
        value = rated.get(name, low)
        if value < low or value > high:
            result.issue(f"{name} must be {low}–{high} at creation (it is {value}).")
    return {name: rated.get(name, low) for name in names}


# --------------------------------------------------------------------------- #
# Templates.
# --------------------------------------------------------------------------- #

def _templates() -> dict[str, Any]:
    from . import (amber, d20, dicebound, ember, fate, fifth, fitd, fourth, gumshoe, gurps,
                   icrpg, ore, osr, percentile, pool, quorum, storyteller, tiny, written)
    return {module.ID: module for module in (
        amber, d20, dicebound, ember, fate, fifth, fitd, fourth, gumshoe, gurps, icrpg, ore,
        osr, percentile, pool, quorum, storyteller, tiny, written)}


_FAMILY_TEMPLATE = {
    "dicebound": "dicebound", "brp": "percentile", "ember": "ember", "ore": "ore",
    "fitd": "fitd", "gumshoe": "gumshoe", "osr": "osr", "tiny": "tiny", "icrpg": "icrpg",
    "gurps": "gurps", "d20": "d20", "fourth": "fourth", "fifth": "fifth", "fate": "fate",
    "storyteller": "storyteller", "amber": "amber", "quorum": "quorum", "pool": "pool",
}


def template_id(ruleset: str, profile: dict | None = None) -> str:
    profile = profile if profile is not None else _profile(ruleset)
    named = str(creation_rules(profile).get("template") or "").strip()
    if named and named in _templates():
        return named
    if profile.get("quorum"):
        return "quorum"
    from ..engines import family_for
    family = family_for(ruleset)
    if family not in _FAMILY_TEMPLATE:
        family = str(profile.get("family") or "")
    if profile.get("sheet") == "dice":
        return "dicebound"
    return _FAMILY_TEMPLATE.get(family, "written")


def _profile(ruleset: str) -> dict:
    from ..systems import profile_for
    return profile_for(ruleset)


def _module(ruleset: str, profile: dict):
    return _templates()[template_id(ruleset, profile)]


def written_plan(profile: dict) -> dict | None:
    """The character creation a rulebook writes for itself, which Rust reads."""
    plan = profile.get("creation")
    return plan if isinstance(plan, dict) and isinstance(plan.get("sections"), list) else None


def own_creation(plan) -> dict:
    """A rulebook's creation section, ready to save. The first fault is the refusal."""
    if not isinstance(plan, dict):
        raise ValueError("Character creation must be a form.")
    if written_plan({"creation": plan}):
        from .. import core_bridge
        found = core_bridge.creation_plan("faults", plan)
        if found:
            raise ValueError(f"{found[0]['path']}: {found[0]['message']}")
    return deepcopy(plan)


def schema(ruleset: str, profile: dict | None = None) -> dict:
    """The builder's sheet for a ruleset."""
    profile = profile if profile is not None else _profile(ruleset)
    plan = written_plan(profile)
    if plan:
        from .. import core_bridge
        return {**core_bridge.creation_plan("form", plan), "template": "book", "ruleset": ruleset}
    module = _module(ruleset, profile)
    built = module.schema(profile)
    built.setdefault("template", module.ID)
    built.setdefault("ruleset", ruleset)
    built["buildable"] = bool(getattr(module, "BUILDABLE", True))
    return built


def check(ruleset: str, draft: dict, *, profile: dict | None = None, roll: str | None = None,
          seed: int | None = None) -> dict:
    """Run a ruleset's creation rules over a draft. ``roll`` names a section to roll."""
    profile = profile if profile is not None else _profile(ruleset)
    plan = written_plan(profile)
    if plan:
        from .. import core_bridge
        read = core_bridge.creation_plan("check", plan, draft if isinstance(draft, dict) else {})
        return {**read, "form": core_bridge.creation_plan("form", plan, read["sheet"])}
    module = _module(ruleset, profile)
    rng = random.Random(seed)
    result = module.check(profile, draft if isinstance(draft, dict) else {}, roll, rng)
    sheet = result.sheet
    sheet["name"] = str(sheet.get("name") or "").strip()
    return result.to_dict()


def check_draft(ruleset: str, sheet: dict, *, roll: str | None = None,
                profile: dict | None = None) -> tuple[dict, dict]:
    """Check a builder's draft, rolling a section first when asked. A roll keeps
    only what the dice changed; the draft comes back with it."""
    profile = profile if profile is not None else _profile(ruleset)
    draft = deepcopy(sheet) if isinstance(sheet, dict) else {}
    result = check(ruleset, draft, profile=profile)
    if roll:
        rolled = check(ruleset, draft, profile=profile, roll=roll,
                       seed=secrets.randbelow(2**31 - 1) + 1)
        for key, value in rolled["sheet"].items():
            if result["sheet"].get(key) != value:
                draft[key] = deepcopy(value)
        result = check(ruleset, draft, profile=profile)
    return draft, result


def own_characters(ruleset: str, rows, profile: dict) -> list[dict]:
    """A ruleset's authored characters, each rules-checked, with unique ids."""
    if not isinstance(rows, list) or len(rows) > 24:
        raise ValueError("A ruleset can keep up to 24 characters.")
    out, seen = [], set()
    for row in rows:
        if not isinstance(row, dict):
            raise ValueError("Each character must be a sheet.")
        draft = {k: deepcopy(v) for k, v in row.items() if k != "id"}
        result = check(ruleset, draft, profile=profile)
        name = result["sheet"].get("name") or "A character"
        if not result["ok"]:
            raise ValueError(f"{name}: {result['issues'][0] if result['issues'] else 'not finished.'}")
        pid = _slug(str(row.get("id") or name))
        while pid in seen:
            pid += "-2"
        seen.add(pid)
        out.append({"id": pid, **draft})
    return out


_ID = re.compile(r"[^a-z0-9]+")


def _slug(text: str) -> str:
    return _ID.sub("-", str(text or "").lower()).strip("-")[:40] or "character"


def catalog_drafts(ruleset: str) -> list[dict]:
    path = CATALOG / f"{ruleset}.json"
    if not path.is_file():
        return []
    try:
        rows = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return []
    return [dict(row) for row in rows if isinstance(row, dict)]


def premades(ruleset: str, profile: dict | None = None) -> list[dict]:
    """Premade characters for a ruleset: shipped ones, then the ruleset file's own."""
    profile = profile if profile is not None else _profile(ruleset)
    rows = catalog_drafts(ruleset) if not profile.get("characters_replace") else []
    own = profile.get("characters")
    if isinstance(own, list):
        rows += [dict(row) for row in own if isinstance(row, dict)]
    out, seen = [], set()
    for draft in rows:
        checked = check(ruleset, draft, profile=profile)
        sheet = checked["sheet"]
        pid = str(draft.get("id") or _slug(sheet.get("name") or "")) or "character"
        while pid in seen:
            pid += "-2"
        seen.add(pid)
        out.append({
            "id": pid,
            "name": sheet.get("name") or pid,
            "concept": str(sheet.get("concept") or sheet.get("occupation") or sheet.get("class")
                           or sheet.get("playbook") or sheet.get("clan") or ""),
            "draft": {k: v for k, v in draft.items() if k != "id"},
            "sheet": sheet,
            "issues": checked["issues"],
            "budgets": checked["budgets"],
        })
    return out


def member_sheet(member: dict) -> dict:
    """The sheet half of a party member, in the entity's data shape."""
    from ..scenario import pc_sheet_data
    return pc_sheet_data(member)


def _custom_maps(member: dict, profile: dict | None) -> tuple[dict, dict]:
    """Collect custom field and track values the seated sheet reads."""
    fields = deepcopy(member["fields"]) if isinstance(member.get("fields"), dict) else {}
    tracks = deepcopy(member["tracks"]) if isinstance(member.get("tracks"), dict) else {}
    spec = profile.get("character") if isinstance(profile, dict) else None
    if isinstance(spec, dict):
        for source, dest in (("fields", fields), ("tracks", tracks)):
            for row in spec.get(source) or []:
                if not isinstance(row, dict):
                    continue
                key = str(row.get("id") or "").strip()
                if key and key in member and key not in dest:
                    dest[key] = deepcopy(member[key])
    return fields, tracks


def apply(engine, pc_id: str, member: dict, *, source: str) -> dict:
    """Lay a chosen character over a player character. Runtime state stays."""
    from ..systems import profile_for

    ent = engine.campaign.entity(pc_id)
    data = member_sheet(member)
    fields, tracks = _custom_maps(member, profile_for(engine.campaign.ruleset))
    if fields:
        data["fields"] = fields
    if tracks:
        data["tracks"] = tracks
    for key in sheet_keys():
        if key in data:
            ent.data[key] = deepcopy(data[key])
        else:
            ent.data.pop(key, None)
    name = str(member.get("name") or "").strip()
    if name:
        ent.name = name
    ent.data["sheet_chosen"] = True
    ent.data["sheet_source"] = source
    return {"actor": ent.id, "name": ent.name, "source": source}


Check = Callable[[dict, dict, "str | None", random.Random], Result]
