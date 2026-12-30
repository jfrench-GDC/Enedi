"""Scenario definition, loading, and validation.

A scenario is a *simple structured file* (YAML, or JSON — JSON is a subset of
YAML) the engine and DM can use: selected ruleset, starting situation, characters,
world details, encounters, and objectives. This matches the concept's "author the
scenario in a simple structured file."

The validator checks for missing information and rules compatibility *before a
session starts*, including the "find disconnected locations" check: a location no
one can reach from the starting location is flagged, as are dangling references to
NPCs, items, or locations.
"""
from __future__ import annotations

from copy import deepcopy
import re
from dataclasses import dataclass, field
from typing import Any, TYPE_CHECKING

from . import attacks as attacks_mod
from .rulings import VERB_PHASE_VERBS, VERB_PHASES, VERB_ALIASES, normalize_verb_phase
from .verbs import CLOCK_VERBS as PUBLISHED_CLOCK_VERBS

if TYPE_CHECKING:
    from .state import Campaign

# Rulesets the engine understands. Extend as new systems are added; each needs
# its own rules implementation + content + a rights assessment (see decision D-006).
# A ruleset is a *name + a content vocabulary the engine understands*. The engine
# itself is ruleset-agnostic: it validates and logs whatever the rules produce, so a
# new system is content + a few rules functions, not a new engine. `dicebound`
# (decision D-013) is Nightmare's content run on an Escape-the-Dark-Castle-style
# economy: attributes live on dice faces, item cards are played by spending dice.
def _supported_rulesets() -> set[str]:
    from .systems import PROFILES
    return set(PROFILES)


# Built-in IDs only. Authored runtimes are resolved from disk on each new launch.
SUPPORTED_RULESETS = _supported_rulesets()


def _resolve_runtime(ruleset: str) -> dict:
    from .systems import resolve_runtime

    try:
        return resolve_runtime(ruleset)
    except ValueError as exc:
        raise ValueError(f"ruleset {ruleset!r} is not supported for play: {exc}") from exc


def _as_list(v) -> list:
    """Normalise a scalar-or-list field to a list, so ``reacts_to: x`` and
    ``reacts_to: [x, y]`` both work."""
    if v is None:
        return []
    if isinstance(v, (list, tuple)):
        return list(v)
    return [v]


def pc_sheet_data(member: dict) -> dict:
    """The character-sheet half of a player character built from a party member.

    Scenarios, premade characters and the character builder all lay down this
    shape; runtime state (dice, inventory, journal) is added by the caller.
    """
    data = {
        "hp": member.get("hp", 10),
        "max_hp": member.get("max_hp", member.get("hp", 10)),
        "ac": member.get("ac", 10),
        "to_hit": member.get("to_hit", 0),
        "damage": member.get("damage"),
        "class": member.get("class"),
        "species": member.get("species", member.get("race")),
        "bab": member.get("bab"),
        "saves": member.get("saves") if isinstance(member.get("saves"), dict) else {},
        "thief_skills": member.get("thief_skills")
            if isinstance(member.get("thief_skills"), dict) else {},
        "locations": member.get("locations") if isinstance(member.get("locations"), dict) else {},
        "willpower": member.get("willpower"),
        "blood": member.get("blood"),
        "humanity": member.get("humanity"),
        "modifiers": member.get("abilities", member.get("modifiers", {})),
        "sanity": member.get("sanity"),
        "max_sanity": member.get("max_sanity", member.get("sanity")),
        "background": str(member.get("background") or "").strip(),
        "look": str(member.get("look") or "").strip(),
        "portrait": str(member.get("portrait") or "").strip(),
        "level": int(member.get("level", 1) or 1),
        "luck": member.get("luck"),
        "skills": dict(member.get("skills") or {}),
        "characteristics": dict(member.get("characteristics") or {}),
        "actions": dict(member.get("actions") or {}),
        "attributes": dict(member.get("attributes") or {}),
        "stats": dict(member.get("stats") or {}),
        "effort": dict(member.get("effort") or {}),
        "ranks": dict(member.get("ranks") or {}),
        "pools": dict(member.get("pools") or {}),
        "investigative": dict(member.get("investigative") or {}),
        "general": dict(member.get("general") or {}),
        "aspects": list(member.get("aspects") or []),
        "stunts": list(member.get("stunts") or []),
        "traits": list(member.get("traits") or []),
        "powers": list(member.get("powers") or []) if isinstance(member.get("powers"), list)
        else ([str(member.get("powers"))] if member.get("powers") else []),
        "heritage": str(member.get("heritage") or "").strip(),
        "weapon_group": str(member.get("weapon_group") or "").strip(),
        "stuff": member.get("stuff"),
        "fate_points": member.get("fate_points"),
        "refresh": member.get("refresh"),
        # Quorum sheet (role + Attention budget).
        "role": str(member.get("role") or "").strip().lower(),
        "attention": member.get("attention"),
        "refresh_attention": member.get("refresh_attention", member.get("attention")),
        "stance": list(member.get("stance") or [])
        if isinstance(member.get("stance"), list) else [],
        "quorum_free_challenge": False,
        "quorum_free_propose_used": False,
        "stress": member.get("stress"),
        "max_stress": member.get("max_stress"),
        "trauma": member.get("trauma"),
        "harm": member.get("harm"),
        "fp": member.get("fp"),
        "physical_stress": list(member.get("physical_stress") or [])
        if isinstance(member.get("physical_stress"), list) else member.get("physical_stress"),
        "mental_stress": list(member.get("mental_stress") or [])
        if isinstance(member.get("mental_stress"), list) else member.get("mental_stress"),
        "consequences": dict(member.get("consequences") or {})
        if isinstance(member.get("consequences"), dict) else {},
        "loot": list(member.get("loot") or []) if isinstance(member.get("loot"), list) else [],
        "occupation": str(member.get("occupation") or member.get("background") or "").strip(),
        "age": member.get("age"),
        "sex": str(member.get("sex") or "").strip(),
        "residence": str(member.get("residence") or "").strip(),
        "birthplace": str(member.get("birthplace") or "").strip(),
        "magic_points": member.get("magic_points"),
        "max_magic_points": member.get("max_magic_points"),
        "mov": member.get("mov"),
        "build": member.get("build"),
        "damage_bonus": member.get("damage_bonus"),
        "occupation_skills": list(member.get("occupation_skills") or [])
        if isinstance(member.get("occupation_skills"), list) else [],
        "weapons": [dict(w) if isinstance(w, dict) else w for w in (member.get("weapons") or [])
                    if isinstance(w, (dict, str))],
        "gear": list(member.get("gear") or []) if isinstance(member.get("gear"), list)
        else ([str(member.get("gear"))] if member.get("gear") else []),
        "spending_level": str(member.get("spending_level") or "").strip(),
        "cash": str(member.get("cash") or "").strip(),
        "assets": str(member.get("assets") or "").strip(),
        "backstory": dict(member.get("backstory") or {})
        if isinstance(member.get("backstory"), dict) else {},
    }
    # Custom sheet keys live under fields and tracks. Zero is a present value.
    if isinstance(member.get("fields"), dict):
        data["fields"] = deepcopy(member["fields"])
    if isinstance(member.get("tracks"), dict):
        data["tracks"] = deepcopy(member["tracks"])
    for key in CREATION_KEYS:
        if key in member and member[key] not in (None, ""):
            data[key] = deepcopy(member[key])
    return data


# Detail from character creation that sheets show beside the numbers.
CREATION_KEYS = (
    "scores", "concept", "features", "proficiencies", "feats", "spells", "defences", "surges",
    "max_surges", "surge_value", "bloodied", "playbook", "alias", "vice", "vice_purveyor",
    "special_abilities", "max_trauma", "clan", "sire", "chronicle", "generation", "blood_per_turn",
    "nature", "demeanor", "disciplines", "backgrounds", "virtues", "humanity_bonus",
    "willpower_bonus", "freebies_left", "health_marked", "merits", "flaws", "talents",
    "mutations", "advantages", "disadvantages", "quirks", "secondary", "skill_points", "thrust",
    "swing", "points", "points_left", "points_spent", "life_form", "type", "starting_ability",
    "starting_loot", "stat_points", "effort_points", "effort_bonus", "basic_loot", "hearts",
    "defense", "alignment", "languages", "speed", "initiative", "focus", "archetype",
    "key_attribute", "key_skill", "friend", "rival", "drives", "description", "method", "race",
    "deity", "point_buy", "skill_ranks", "domains", "background_choice", "asi_choice",
    "class_skills", "extra_skills", "expertise", "proficiency_bonus", "traits_text", "ideals",
    "bonds", "flaws_text", "human_bonus", "trained", "at_will", "encounter", "daily", "weapon",
    "armour", "shield", "weapon_damage", "weapon_ability", "weapon_proficiency", "skill_dice",
    "special_dice", "mastered", "trade", "belief", "parentage", "items", "rolled", "hp_roll",
    "thac0", "hunger", "power", "hit_dice",
    # Numbers a ruleset declares for its own characters.
    "fields", "tracks",
)


def member_dice(member: dict) -> "list":
    """Build the dice of a party member (dicebound) as validated :class:`Die` objects.

    ``dice`` is a list of ``{id, faces: [ {attr: pts}, ... ]}``; a blank face is
    ``null`` / ``0`` / ``blank`` / ``{}``. Returns ``[]`` for a member with no dice.
    """
    from .dice import Die
    out = []
    for die in member.get("dice") or []:
        out.append(Die(id=die.get("id", "die"), faces=die.get("faces", [])))
    return out


def dice_attributes(dice: "list") -> "set":
    """The set of attributes any of a member's dice can ever show. Used to warn when an
    ability costs an attribute no die can roll (a card that can never be played)."""
    attrs = set()
    for die in dice:
        for face in (die.faces if hasattr(die, "faces") else die.get("faces", [])):
            for attr in face:
                attrs.add(str(attr))
    return attrs


def _objective_updates(raw) -> list:
    """An aim's reworded text: ``[{requires_fact, description}]``, in authored order."""
    steps = []
    for step in raw if isinstance(raw, list) else []:
        if not isinstance(step, dict):
            continue
        fact = str(step.get("requires_fact") or "").strip()
        text = " ".join(str(step.get("description") or "").split())
        if fact and text:
            steps.append({"requires_fact": fact, "description": text})
    return steps


def _collect_learned(node, out: set, depth: int = 0) -> None:
    """Every fact id an authored ``learn`` list names, anywhere under ``node``."""
    if depth > 12:
        return
    if not isinstance(node, (dict, list)):
        node = getattr(node, "__dict__", None)
        if not isinstance(node, dict):
            return
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "learn":
                out.update(str(i) for i in (value if isinstance(value, list) else [value]))
            else:
                _collect_learned(value, out, depth + 1)
    else:
        for value in node:
            _collect_learned(value, out, depth + 1)


@dataclass
class NPC:
    id: str
    name: str
    personality: str = ""
    motivations: str = ""
    knowledge: list = field(default_factory=list)
    relationships: list = field(default_factory=list)  # free-text for now
    reacts_to: list = field(default_factory=list)  # fact-ids that shift this NPC's attitude
    data: dict = field(default_factory=dict)

    def context(self) -> str:
        """Characterisation for the DM to perform this NPC.

        Knowledge ceilings live in the Mnestic/graph pack (``What X knows and may
        say``). Authored ``lines`` are reference beats for tone — paraphrase in
        character; do not paste as a monologue. Graph post-check enforces the ceiling.
        """
        lines = [f"{self.name} — {self.personality}".rstrip(" —")]
        if self.motivations:
            lines.append(f"  wants: {self.motivations}")
        if self.relationships:
            lines.append("  relations: " + "; ".join(self.relationships))
        from .graph import npc_reference_beats
        beats = [] if self.knowledge else npc_reference_beats(self.data or {})
        if beats:
            lines.append(
                "  voice sample (how they talk — do not reuse its words): " + beats[0]
            )
        lines.append(
            "  speech: answer what was said; HARD CEILING below is law; "
            "graph will strip inventions"
        )
        return "\n".join(lines)


@dataclass
class Location:
    id: str
    name: str
    description: str = ""
    exits: list = field(default_factory=list)
    # Situational modifiers the environment imposes on checks resolved here (decision
    # D-013 / open question O-019): a {tag-or-ability: dc_shift} table. Fog raises a
    # Vision/Perception check; a solid room's walls might raise a 'pry'. A check looks
    # up its tag first, then its ability, so one table shifts many different checks.
    modifies: dict = field(default_factory=dict)
    # Places a look can make out. Items live on a place (`feature`), and a tucked
    # item stays hidden until the player looks at that one place.
    features: list = field(default_factory=list)
    # The place's light level (decision D-018): ``darkness`` / ``fog`` / ``dim`` /
    # ``lit``. It bends Vision checks (downgraded by the player's light) and drains
    # Sanity each round; a ``lit`` room instead heals a flat amount on entry.
    # See :mod:`dmcore.environment` for the table.
    environment: str = ""
    # A place can pull an encounter onto itself when its clock says the scene
    # has turned (the slipway draws the red procession once the skiff is gone).
    draws: str = ""
    # Authored beats that fire when a counted clock round is reached, once each.
    # Each entry: {after_round: int, do: cast_off|close_in|draw|wake|note,
    # optional text}. Counted rounds are per-location player rolls / combat, not
    # preamble pool rolls for look/spend. Leaving pauses that place's count.
    clock: list = field(default_factory=list)
    # Looping beds for this place. Filenames in the scenario's ``.audio`` folder.
    # The player crossfades each one when the location changes.
    # ``ambience`` is the primary bed (string). ``ambience_layers`` stacks extra
    # beds under it: ["file.mp3", ...] or [{file, gain}, ...].
    # Optional ``ambience_gain`` / ``music_gain`` are 0..1 mixer levels.
    ambience: str = ""
    ambience_layers: list = field(default_factory=list)
    ambience_gain: float | None = None
    music: str = ""
    music_gain: float | None = None
    # Walking surface for transition footsteps: wood | stone | gravel | leaves | mud.
    # Plays ``footsteps-<surface>.mp3`` from the scenario audio folder on a move in.
    surface: str = ""
    # Optional place art: ``scenario.yaml|file.png`` (scenario ``.art`` / ``.locations``).
    art: str = ""


def parse_sound_ref(raw) -> dict | None:
    """Normalize an authored one-shot: filename or {file|name, gain?} → {file, gain?}."""
    if raw is None:
        return None
    if isinstance(raw, dict):
        name = str(raw.get("file") or raw.get("name") or "").strip()
        if not name:
            return None
        out = {"file": name}
        if raw.get("gain") is not None:
            try:
                out["gain"] = max(0.0, min(1.0, float(raw.get("gain"))))
            except (TypeError, ValueError):
                pass
        return out
    name = str(raw or "").strip()
    return {"file": name} if name else None


def sound_from_map(mapping, key: str) -> dict | None:
    """Look up one authored sound in a ``sounds`` map."""
    if not isinstance(mapping, dict):
        return None
    return parse_sound_ref(mapping.get(key))


def optional_gain(raw, default: float | None = None) -> float | None:
    """Parse an optional 0..1 gain; invalid values fall back to default."""
    if raw is None or raw == "":
        return default
    try:
        return max(0.0, min(1.0, float(raw)))
    except (TypeError, ValueError):
        return default


@dataclass
class Item:
    id: str
    name: str
    kind: str = "generic"  # weapon | armor | consumable | clue | ...
    effect: Any = None  # e.g. {"ac": 1} or {"heal": 3}
    abilities: list = field(default_factory=list)  # dicebound: card abilities [{name,cost,effect,check?}]
    # Light tier (decision D-018): how strongly this item pushes back the dark.
    # 0 = not a lightsource; 1 = candle; 2 = lantern. It downgrades the environment
    # the player stands in (see :mod:`dmcore.environment`).
    light: int = 0
    data: dict = field(default_factory=dict)


@dataclass
class Encounter:
    id: str
    name: str
    trigger: "str | None" = None  # what brings it on (optional)
    location: "str | None" = None
    enemies: list = field(default_factory=list)  # each: {name, hp, ac, to_hit?, damage}
    reward: Any = None
    note: str = ""
    # ``boss`` awards more face-points when the fight clears.
    tier: str = ""


@dataclass
class Scenario:
    id: str
    title: str
    ruleset: str
    description: str = ""
    starting_location: str = ""
    setup: str = ""  # the opening narration a participant reads aloud
    # Narration register for the AI GM (genre, diction, taboos). Empty → family default.
    voice: str = ""
    npcs: dict = field(default_factory=dict)
    locations: dict = field(default_factory=dict)
    items: dict = field(default_factory=dict)
    encounters: dict = field(default_factory=dict)
    objectives: list = field(default_factory=list)
    facts: list = field(default_factory=list)
    party: list = field(default_factory=list)  # default player characters
    # Defence reactions offered while an enemy attack is pending (block/dodge/cover).
    # Each: {id, name, cost: {attribute: points}, defence: int, text}
    reactions: list = field(default_factory=list)
    # Per-scenario overrides of the system's verb phases (D-033): verb -> combat |
    # noncombat | either. Empty means the system defaults stand.
    verb_phase: dict = field(default_factory=dict)
    # Authored Charles journal passages: {id, title?, text, unlock, expands?}.
    journal: list = field(default_factory=list)
    raw: dict = field(default_factory=dict)

    # -- lookups by id or (case-insensitive) name --
    def lookup(self, table: dict, key: str):
        if key in table:
            return table[key]
        low = key.lower()
        for k, v in table.items():
            if k.lower() == low or getattr(v, "name", "").lower() == low:
                return v
        return None

    def npc(self, key: str) -> "NPC | None":
        return self.lookup(self.npcs, key)

    def location(self, key: str) -> "Location | None":
        return self.lookup(self.locations, key)

    # -- validation --
    def validate(self, *, campaign: Campaign | None = None) -> list[str]:
        """Check a new launch or a resume, which uses the save's pinned runtime."""
        issues: list[str] = []
        try:
            if campaign is None:
                _resolve_runtime(self.ruleset)
            else:
                if campaign.scenario_id != self.id or campaign.ruleset != self.ruleset:
                    raise ValueError("The saved campaign no longer matches this scenario's ruleset")
                campaign.runtime_spec()
        except ValueError as exc:
            issues.append(str(exc))
        if not self.starting_location:
            issues.append("no starting_location set")
        else:
            start = self.location(self.starting_location)
            if start is None:
                issues.append(f"starting_location {self.starting_location!r} is not a defined location")
            else:
                issues.extend(self._disconnected_locations(start.id))
        # references
        for enc in self.encounters.values():
            issues.extend(self._validate_encounter(enc))
            issues.extend(self._validate_enemies(enc))
        for f in self.facts:
            issues.extend(self._validate_fact(f))
        issues.extend(self._validate_environments())
        issues.extend(self._validate_clocks())
        # Attribute dice belong to the dicebound ruleset. Another ruleset keeps
        # its own character numbers and is not checked against those faces.
        if self.ruleset == "dicebound":
            issues.extend(self._validate_dice())
        issues.extend(self._validate_reactions())
        issues.extend(self._validate_verb_phase())
        issues.extend(self._validate_knife_mentions())
        issues.extend(self._validate_objective_updates())
        issues.extend(self._validate_journal())
        if not self.objectives:
            issues.append("warning: no objectives defined")
        return issues

    def builtin_issues(self) -> list[str]:
        """What the Python builtins ask of a scenario. The native host checks the
        rest itself, in ``core/src/scenario_check.rs``."""
        issues: list[str] = []
        try:
            _resolve_runtime(self.ruleset)
        except ValueError as exc:
            issues.append(str(exc))
        for enc in self.encounters.values():
            issues.extend(self._validate_enemies(enc))
        issues.extend(self._validate_environments())
        issues.extend(self._validate_clocks())
        if self.ruleset == "dicebound":
            issues.extend(self._validate_dice())
        issues.extend(self._validate_reactions())
        issues.extend(self._validate_verb_phase())
        issues.extend(self._validate_knife_mentions())
        return issues

    def _validate_journal(self) -> list[str]:
        """Journal entries: unique ids, a valid trigger, and a trigger that points at something real (D-037)."""
        issues: list[str] = []
        seen: set[str] = set()
        features = {str(f.get("id")) for loc in self.locations.values()
                    for f in (getattr(loc, "features", None) or []) if isinstance(f, dict)}
        fact_ids = {str(f.get("id")) for f in self.facts if isinstance(f, dict) and f.get("id")}
        foes = {str(enc.id) for enc in self.encounters.values()}
        for enc in self.encounters.values():
            for foe in enc.enemies:
                for key in ("id", "name", "template_id"):
                    if foe.get(key):
                        foes.add(str(foe[key]))
                        foes.add(str(foe[key]).lower().replace(" ", "-"))
        needs = {"enter": ("location", self.locations), "read": ("item", self.items),
                 "talk": ("npc", self.npcs)}
        known = {"start", "enter", "read", "talk", "examine", "recall", "learn", "see_enemy", "defeat"}
        for entry in self.journal:
            if not isinstance(entry, dict):
                continue
            eid = str(entry.get("id") or "").strip()
            if not eid:
                issues.append("journal entry without an id")
                continue
            if eid in seen:
                issues.append(f"journal entry {eid!r} is authored twice")
            seen.add(eid)
            if not str(entry.get("text") or "").strip():
                issues.append(f"journal entry {eid!r} has no text")
            unlock = entry.get("unlock")
            if not isinstance(unlock, dict) or not unlock:
                issues.append(f"journal entry {eid!r} has no unlock trigger")
                continue
            on = str(unlock.get("on", unlock.get(True)) or "").strip()
            if on not in known:
                issues.append(f"journal entry {eid!r} has unknown trigger {on!r}")
                continue
            if on in needs:
                key, table = needs[on]
                ref = str(unlock.get(key) or "").strip()
                if not ref or self.lookup(table, ref) is None:
                    issues.append(f"journal entry {eid!r} {on} trigger names unknown {key} {ref!r}")
            elif on in ("examine", "recall"):
                ref = str(unlock.get("feature") or "").strip()
                if ref not in features:
                    issues.append(f"journal entry {eid!r} {on} trigger names unknown feature {ref!r}")
            elif on == "learn":
                ref = str(unlock.get("fact") or "").strip()
                if ref not in fact_ids:
                    issues.append(f"journal entry {eid!r} learn trigger names unknown fact {ref!r}")
            elif on in ("see_enemy", "defeat"):
                ref = str(unlock.get("enemy") or "").strip()
                if not ref:
                    issues.append(f"journal entry {eid!r} {on} trigger names no enemy")
                elif ref not in foes:
                    issues.append(f"warning: journal entry {eid!r} {on} trigger names enemy {ref!r}, "
                                  "which no encounter holds")
        for entry in self.journal:
            parent = str((entry or {}).get("expands") or "").strip() if isinstance(entry, dict) else ""
            if parent and parent not in seen:
                issues.append(f"journal entry {entry.get('id')!r} expands unknown entry {parent!r}")
        return issues

    def _validate_objective_updates(self) -> list[str]:
        """An aim's reworded text (``updates``) must name a real fact something teaches (D-036)."""
        issues: list[str] = []
        fact_ids = {str(f.get("id")) for f in self.facts if isinstance(f, dict) and f.get("id")}
        taught: set[str] = set()
        for source in (self.items.values(), self.locations.values(), self.npcs.values(),
                       self.encounters.values()):
            for row in source:
                _collect_learned(row, taught)
        for obj in self.objectives:
            if not isinstance(obj, dict) or not obj.get("updates"):
                continue
            name = str(obj.get("name") or "?")
            raw = obj.get("updates")
            if not isinstance(raw, list):
                issues.append(f"aim {name!r} updates must be a list of "
                              "{requires_fact, description}")
                continue
            for step in raw:
                fid = str(step.get("requires_fact") or "").strip() if isinstance(step, dict) else ""
                text = str(step.get("description") or "").strip() if isinstance(step, dict) else ""
                if not fid or not text:
                    issues.append(f"aim {name!r} has an update missing its fact or wording")
                elif fid not in fact_ids:
                    issues.append(f"aim {name!r} update waits on unknown fact {fid!r}")
                elif fid not in taught:
                    issues.append(
                        f"warning: aim {name!r} update waits on fact {fid!r}, "
                        "which no item teaches; the wording never changes")
        return issues

    def _validate_knife_mentions(self) -> list[str]:
        """A knife route should have a reachable mention (D-035). Soft warnings only.

        ``knife.revealed_by`` names the talk topic whose reply brings the knife
        up. It must be a topic the engine can run (``ask``), have an authored
        line, and that line should actually mention the knife.
        """
        issues: list[str] = []
        for npc in self.npcs.values():
            block = npc.data.get("knife")
            if not isinstance(block, dict) or not block:
                continue
            who = npc.name or npc.id
            topic = str(block.get("revealed_by") or "").strip().lower()
            if not topic:
                issues.append(
                    f"warning: {who!r} has knife routes but no mention (knife.revealed_by); "
                    "the knife can be asked for from the start")
                continue
            lines = npc.data.get("lines") if isinstance(npc.data.get("lines"), dict) else {}
            text = str(lines.get(topic) or "").strip()
            if topic != "ask":
                issues.append(
                    f"warning: {who!r} knife.revealed_by {topic!r} is not a question topic; "
                    "only 'ask' reveals the knife")
            elif not text:
                issues.append(
                    f"warning: {who!r} knife.revealed_by {topic!r} has no authored line")
            elif not re.search(r"\b(knife|blade)\b", text, re.IGNORECASE):
                issues.append(
                    f"warning: {who!r} line {topic!r} never mentions the knife")
        return issues

    # Clock verbs the engine can run (dmcore.verbs.CLOCK_VERBS).
    # cast_off / close_in stay dock-shaped; draw / wake / note are general linger beats.
    CLOCK_VERBS = PUBLISHED_CLOCK_VERBS

    def _validate_clocks(self) -> list[str]:
        """Flag unknown clock verbs, missing note text, and bad draws targets."""
        issues: list[str] = []
        for loc in self.locations.values():
            for beat in loc.clock or []:
                if not isinstance(beat, dict):
                    issues.append(f"location {loc.name!r} has a clock beat that is not a mapping")
                    continue
                verb = str(beat.get("do") or "").strip()
                if not verb:
                    issues.append(f"location {loc.name!r} has a clock beat with no do")
                    continue
                known = set(self.CLOCK_VERBS)
                try:
                    from . import world as worlds
                    from .systems import profile_for
                    catalog = worlds.normalize_world(
                        (profile_for(self.ruleset) or {}).get("world")
                    )
                    known |= set((catalog.get("clock_ops") or {}).keys())
                except Exception:
                    pass
                if verb not in known:
                    issues.append(
                        f"location {loc.name!r} clock do {verb!r} is not supported "
                        f"(known: {', '.join(sorted(known))})"
                    )
                if verb == "climate" and not str(beat.get("climate") or "").strip():
                    issues.append(
                        f"location {loc.name!r} clock climate needs a climate id"
                    )
                when = beat.get("after_round")
                try:
                    if int(when or 0) <= 0:
                        issues.append(
                            f"location {loc.name!r} clock after_round must be a positive int"
                        )
                except (TypeError, ValueError):
                    issues.append(
                        f"location {loc.name!r} clock after_round {when!r} is not an int"
                    )
                if verb == "note" and not str(beat.get("text") or "").strip():
                    issues.append(f"location {loc.name!r} clock note needs a text line")
                if verb == "draw":
                    enc = str(beat.get("encounter") or loc.draws or "").strip()
                    if not enc:
                        issues.append(
                            f"location {loc.name!r} clock draw needs draws: or encounter:"
                        )
                    elif enc not in self.encounters:
                        issues.append(
                            f"location {loc.name!r} clock draw references unknown "
                            f"encounter {enc!r}"
                        )
                if verb == "cast_off" and loc.id != "the-dock":
                    issues.append(
                        f"location {loc.name!r} must not use cast_off "
                        f"(that verb belongs on the dock)"
                    )
            if loc.draws and loc.draws not in self.encounters:
                issues.append(
                    f"location {loc.name!r} draws unknown encounter {loc.draws!r}"
                )
        return issues

    def _validate_verb_phase(self) -> list[str]:
        """A retagged verb must name a real verb and one of the three phases."""
        if not self.verb_phase:
            return []
        if not isinstance(self.verb_phase, dict):
            return ["verb_phase must map verb names to combat, noncombat, or either"]
        issues: list[str] = []
        for verb, phase in self.verb_phase.items():
            name = VERB_ALIASES.get(str(verb), str(verb))
            if name not in VERB_PHASE_VERBS:
                issues.append(f"verb_phase names unknown verb {verb!r}")
            if str(phase or "").strip().lower() not in VERB_PHASES:
                issues.append(
                    f"verb_phase {verb!r} must be one of {', '.join(VERB_PHASES)}"
                )
        return issues

    def _validate_reactions(self) -> list[str]:
        """Defence reactions are optional, but a malformed one would offer the player
        a button that cannot resolve. Catch the cheap mistakes at author time."""
        issues: list[str] = []
        seen = set()
        for r in self.reactions:
            if not isinstance(r, dict):
                issues.append("reaction entry is not a mapping")
                continue
            rid = r.get("id")
            if not rid:
                issues.append("reaction missing an id")
                continue
            if rid in seen:
                issues.append(f"duplicate reaction id {rid!r}")
            seen.add(rid)
            if not r.get("cost"):
                issues.append(f"reaction {rid!r} has no dice cost")
            if int(r.get("defence", 0) or 0) <= 0:
                issues.append(f"reaction {rid!r} has no defence value")
        return issues

    def _validate_dice(self) -> list[str]:
        """Per-face-cap enforcement (a hard rule) plus a soft warning when a card's
        ability costs an attribute no die can ever show."""
        issues: list[str] = []
        for member in self.party:
            dice = member_dice(member)
            if not dice:
                continue
            from .systems import profile_for
            from .dice import attribute_points
            tuned = profile_for(self.ruleset).get("rules") or {}
            for die in dice:
                issues.extend(die.validate(face_cap=tuned.get("face_cap")))
            budget = int(tuned.get("point_budget", 10))
            attributes = tuple(tuned.get("attributes") or ())
            totals = attribute_points(dice)
            total = sum(totals.values())
            if total != budget:
                issues.append(
                    f"{member.get('name', 'a character')}: dice faces total {total} "
                    f"points; level 1 is {budget}"
                )
            for attr in totals:
                if attr not in attributes and totals[attr]:
                    issues.append(
                        f"{member.get('name', 'a character')}: die face uses {attr!r}, "
                        f"which is not a stat (stats are {', '.join(attributes)})"
                    )
            attrs = dice_attributes(dice)
            for it in self.items.values():
                for ab in it.abilities:
                    if not isinstance(ab, dict):
                        continue
                    for attr in (ab.get("cost") or {}):
                        if attr not in attrs:
                            issues.append(
                                f"warning: ability {ab.get('name', '?')!r} on {it.name!r} "
                                f"costs {attr!r}, but no die can roll {attr!r} — it can never be played"
                            )
        return issues

    def _validate_environments(self) -> list[str]:
        """Flag a location whose ``environment`` names a status the engine does not know.

        A missing/empty environment is fine (a plain, unmodified place); a *typo*
        (e.g. ``foggy``) would silently behave as ``dim`` — so we warn on it.
        """
        from .environment import known_status
        issues: list[str] = []
        for loc in self.locations.values():
            env = (loc.environment or "").strip().lower()
            if env and not known_status(env):
                issues.append(
                    f"location {loc.name!r} has environment {env!r}, which is not a "
                    f"known status (darkness / fog / dim / lit) — it will behave as 'dim'"
                )
        return issues

    def _disconnected_locations(self, start_id: str) -> list[str]:
        """BFS/DFS over location exits; flag locations unreachable from the start.

        This is the 'find disconnected locations' check the concept asks for, as a
        tiny demonstration of the living-world-graph idea.
        """
        reachable = {start_id}
        queue = [start_id]
        while queue:
            cur = queue.pop()
            loc = self.locations.get(cur)
            if not loc:
                continue
            for ex in loc.exits:
                target = self.lookup(self.locations, ex)
                if target and target.id not in reachable:
                    reachable.add(target.id)
                    queue.append(target.id)
        for lid in self.locations:
            if lid not in reachable:
                return [f"location {self.locations[lid].name!r} is unreachable "
                        f"from the starting location {self.locations[start_id].name!r}"]
        return []

    def _foe_in_book(self, template) -> bool:
        from .systems import profile_for
        document = profile_for(getattr(self, "ruleset", "") or "").get("procedures") or {}
        fight = (document.get("journeys") or {}).get("fight") or {}
        return any(row.get("id") == template for row in fight.get("foes") or [])

    def _validate_encounter(self, enc: Encounter) -> list[str]:
        issues: list[str] = []
        if enc.location and self.location(enc.location) is None:
            issues.append(f"encounter {enc.name!r} references unknown location {enc.location!r}")
        if not enc.enemies and not enc.trigger:
            issues.append(f"encounter {enc.name!r} has no enemies and no trigger")
        return issues

    def _validate_enemies(self, enc: Encounter) -> list[str]:
        issues: list[str] = []
        from .engines import family_for
        storyteller = family_for(getattr(self, "ruleset", "") or "") == "storyteller"
        for e in enc.enemies:
            if "ac" not in e and self._foe_in_book(e.get("template_id") or e.get("template")):
                # The book's own fight rules give this foe its health and moves.
                if "name" not in e:
                    issues.append(f"enemy in {enc.name!r} missing 'name'")
                continue
            required = ("name", "hp") if storyteller else ("name", "hp", "ac")
            for req in required:
                if req not in e:
                    issues.append(f"enemy in {enc.name!r} ({e.get('name', '?')}) missing {req!r}")
            multi = bool(e.get("attacks")) or bool(e.get("attack_choice"))
            if multi:
                for problem in attacks_mod.validate(e):
                    issues.append(f"enemy {e.get('name', '?')} in {enc.name!r}: {problem}")
            elif storyteller:
                has_pool = e.get("pool") not in (None, "")
                has_dice = e.get("damage") not in (None, "")
                if not has_pool and not has_dice:
                    issues.append(
                        f"enemy {e.get('name', '?')} in {enc.name!r} has no dice pool")
            elif e.get("damage") is None and "damage" not in e:
                # an enemy without a damage line just can't deal damage — warn, don't block
                issues.append(f"enemy {e.get('name', '?')} in {enc.name!r} has no damage formula")
        return issues

    def _validate_fact(self, f) -> list[str]:
        issues: list[str] = []
        text = f.get("text") if isinstance(f, dict) else getattr(f, "text", None)
        if not text:
            issues.append("a fact has no text")
        return issues

    # -- build a starting Campaign from this scenario --
    def build_campaign(
        self, campaign_id: str, *, seed: int | None = None,
        pinned_runtime: dict | None = None,
    ) -> Campaign:
        from . import kernels
        from .state import Campaign, Entity, Edge, Fact, KERNEL_ACTOR_KINDS, pin_declarative_runtime

        check_pin = None
        if pinned_runtime is not None:
            if not isinstance(pinned_runtime, dict) or not pinned_runtime.get("kind"):
                raise ValueError("Pinned runtime is missing")
            # Replay already holds the executable rules. Do not consult the live profile.
            runtime = pinned_runtime
            if runtime["kind"] == "legacy" and _resolve_runtime(self.ruleset)["kind"] not in ("builtin", "authored"):
                raise ValueError("Pinned runtime is missing")
            snapshot = deepcopy(runtime) if runtime.get("kind") == "declarative" else None
            if runtime["kind"] == "checks":
                check_pin = deepcopy(runtime)
        else:
            runtime = _resolve_runtime(self.ruleset)
            from .systems import check_snapshot
            snapshot = None
            if runtime["kind"] == "declarative":
                pool_host = runtime["spec"]["host"] == kernels.HOST
                snapshot = pin_declarative_runtime(
                    runtime["spec"], runtime.get("revision"),
                    executor="rust" if pool_host else None,
                    check=None if pool_host else check_snapshot(self.ruleset))
            elif runtime["kind"] in ("builtin", "authored"):
                check_pin = check_snapshot(self.ruleset)
                if check_pin is not None:
                    from .wave3_play import catalog_procedure_pin
                    seated = catalog_procedure_pin(self.ruleset)
                    if seated is None and runtime["kind"] == "authored":
                        from .systems import profile_for
                        profile = profile_for(self.ruleset)
                        document = profile.get("procedures")
                        if (
                            profile.get("procedures_origin") == "authored"
                            and isinstance(document, dict)
                            and document.get("procedures")
                        ):
                            from .procedure_play import pin
                            seated = pin(document, profile.get("revision") or document.get("revision"))
                    if seated is not None:
                        check_pin = dict(check_pin, procedures=seated)
        protocol = kernels.quorum_protocol_for(self.ruleset, snapshot["spec"] if snapshot else None)
        if runtime.get("kind") == "procedures":
            if pinned_runtime is not None:
                snapshot = deepcopy(pinned_runtime)
            else:
                from .procedure_play import pin
                snapshot = pin(runtime["document"], runtime["revision"])
                check_pin = check_snapshot(self.ruleset)
                if check_pin is not None:
                    check_pin = dict(check_pin, procedures=snapshot)
                    snapshot = None

        runtime_pin = check_pin or snapshot
        # New Dicebound tables keep the check pin and add the procedure
        # document for the pool, faces, marks, hands, clock, and blows.
        # A replay supplies the saved runtime, so an older save without
        # that document is not rewritten.
        if (
            pinned_runtime is None
            and self.ruleset == "dicebound"
            and isinstance(runtime_pin, dict)
            and runtime_pin.get("kind") == "checks"
            and "dicebound" not in runtime_pin
        ):
            from .dicebound_play import catalog_pin
            from .systems import profile_for
            runtime_pin = dict(runtime_pin)
            profile = profile_for(self.ruleset)
            held = catalog_pin(profile)
            from .dicebound_play import bargain_from_rules
            bargain = bargain_from_rules(profile.get("rules") or {})
            if bargain:
                held = dict(held)
                held["bargain"] = bargain
            runtime_pin["dicebound"] = held
        c = Campaign(
            id=campaign_id,
            scenario_id=self.id,
            ruleset=self.ruleset,
            current_location=self.starting_location or None,
            runtime=runtime_pin,
        )
        if snapshot is not None:
            hard = [issue for issue in self.validate(campaign=c) if not issue.startswith("warning:")]
            if hard:
                raise ValueError("; ".join(hard))
            start = self.location(self.starting_location)
            if start is not None:
                c.current_location = start.id
        # NPCs
        for npc in self.npcs.values():
            e = Entity(id=npc.id, kind="npc", name=npc.name, data={
                "personality": npc.personality,
                "motivations": npc.motivations,
                "knowledge": list(npc.knowledge),
                "relationships": list(npc.relationships),
                **npc.data,
            })
            c.entities[npc.id] = e
        # Items (as world entities + starting inventory hooks)
        for it in self.items.values():
            c.entities[it.id] = Entity(
                id=it.id, kind="object", name=it.name,
                data={"kind": it.kind, "effect": it.effect,
                      "light": it.light,
                      "abilities": list(it.abilities), **it.data})
        # Locations (as entities too, so the graph can reference them)
        for loc in self.locations.values():
            raw_loc = {}
            if isinstance(self.raw, dict):
                for row in self.raw.get("locations") or []:
                    if isinstance(row, dict) and row.get("id") == loc.id:
                        raw_loc = row
                        break
            c.entities[loc.id] = Entity(id=loc.id, kind="location", name=loc.name,
                                       data={"description": loc.description,
                                            "exits": list(loc.exits),
                                            "modifies": dict(loc.modifies or {}),
                                            "environment": loc.environment,
                                            "draws": loc.draws or "",
                                            "clock": [dict(b) for b in (loc.clock or [])],
                                            "ambience": loc.ambience or "",
                                            "ambience_layers": list(loc.ambience_layers or []),
                                            "ambience_gain": loc.ambience_gain,
                                            "music": loc.music or "",
                                            "music_gain": loc.music_gain,
                                            "surface": loc.surface or "",
                                            "art": loc.art or "",
                                            "features": [dict(f) for f in (loc.features or [])],
                                            "exit_locks": dict(raw_loc.get("exit_locks") or {}),
                                            "target": raw_loc.get("target")})
        # Objectives
        for obj in self.objectives:
            name = obj.get("name") if isinstance(obj, dict) else str(obj)
            meta = {
                "status": "open",
                "description": obj.get("description", "") if isinstance(obj, dict) else "",
                "when": obj.get("when", "start") if isinstance(obj, dict) else "start",
            }
            if isinstance(obj, dict) and obj.get("requires_fact"):
                meta["requires_fact"] = str(obj.get("requires_fact"))
            steps = _objective_updates(obj.get("updates") if isinstance(obj, dict) else None)
            if steps:
                meta["updates"] = steps
            c.objectives[name] = meta
        # Facts (world / character / gm_secret / uncertain)
        for f in self.facts:
            kind = f.get("kind", "world") if isinstance(f, dict) else "world"
            text = f.get("text", "") if isinstance(f, dict) else str(f)
            known_by = f.get("known_by", []) if isinstance(f, dict) else []
            c.facts.append(Fact(id=f.get("id", __import__("uuid").uuid4().hex[:12]),
                               kind=kind, text=text, known_by=list(known_by)))
        # Party (default player characters), expanding inventory refs to items.
        from .systems import profile_for
        from .dice import proficiency_from_dice, conform_dice, dice_shape
        tuned = {} if snapshot else (profile_for(self.ruleset).get("rules") or {})
        for member in self.party:
            dice = [d.to_dict() for d in member_dice(member)]  # dicebound: stable faces
            if dice and tuned:
                dice = conform_dice(dice, tuned)
            e = Entity(
                id=member.get("id", member.get("name", "pc")),
                kind="pc",
                name=member.get("name", "PC"),
                data={
                    **pc_sheet_data(member),
                    "dice": dice,
                    "pool": {},
                    "inventory": [],
                    # Count of unlocked faces that show each attribute. Stored so the
                    # sheet matches a check; a locked die is excluded.
                    "proficiency": proficiency_from_dice(
                        dice,
                        unlocked=int(
                            member.get(
                                "dice_unlocked",
                                dice_shape(tuned)[0] if tuned else 2,
                            ) or (dice_shape(tuned)[0] if tuned else 2)
                        ),
                    ),
                    # The phone starts at character creation until the player forges
                    # dice or keeps this example. Characters with no dice skip it.
                    "dice_chosen": not bool(dice),
                    # A new run opens on "who are you": this character as written,
                    # a premade for the ruleset, or one the player builds.
                    "sheet_chosen": member.get("choose_sheet", True) is False,
                    # The 25-point HP/Sanity split is a dicebound creation step
                    # (D-020). Other rulesets bring their own sheet.
                    "vitals_chosen": member.get("vitals_chosen", not bool(dice)),
                    # Dicebound progression: unspent face-points and how many dice
                    # the character may carry (third die via Quilp's bargain).
                    "face_points": int(member.get("face_points", 0) or 0),
                    "dice_unlocked": int(
                        member.get("dice_unlocked", dice_shape(tuned)[0] if tuned else 2)
                        or (dice_shape(tuned)[0] if tuned else 2)
                    ),
                    # Defence reactions available while an enemy attack is pending.
                    # Data-driven (see the scenario's top-level `reactions`), so a
                    # different setting can offer different ways to spend leftover dice.
                    "reactions": [dict(r) for r in self.reactions],
                    # Scenario retags of verb phases (D-033); the system table is the base.
                    "verb_phase": normalize_verb_phase(self.verb_phase),
                    # Places whose names the player has earned: the start, anywhere
                    # they have walked, and anywhere a scene has named aloud.
                    "known_places": [c.current_location] if c.current_location else [],
                    # Authored journal book + unlock order (Charles's casebook).
                    "journal_book": [dict(e) for e in (self.journal or [])
                                     if isinstance(e, dict) and e.get("id")],
                    "journal_unlocked": [
                        str(e.get("id"))
                        for e in (self.journal or [])
                        if isinstance(e, dict) and e.get("id")
                        and isinstance(e.get("unlock"), dict)
                        and str(e.get("unlock", {}).get("on") or "") == "start"
                    ],
                    "journal_talk": {},
                },
            )
            for ref in member.get("inventory", []):
                item = self.lookup(self.items, ref)
                if item is None:
                    continue  # dangling ref: validator should have caught it
                e.data["inventory"].append({"id": item.id, "name": item.name,
                                           "kind": item.kind, "effect": item.effect,
                                           "abilities": item.abilities})
            if protocol is not None:
                from .engines import quorum as quorum_mod
                role = quorum_mod.normalize_role(e.data.get("role") or member.get("role"))
                e.data["role"] = role
                attn = member.get("attention")
                if attn is None:
                    attn = quorum_mod.DEFAULT_ATTENTION
                e.data["attention"] = int(attn)
                refresh = member.get("refresh_attention", attn)
                e.data["refresh_attention"] = int(refresh if refresh is not None else attn)
                e.data["hp"] = e.data.get("hp") or 1
                e.data["max_hp"] = e.data.get("max_hp") or e.data["hp"]
                # Adjacent exits are visible on the rail — protocol ops know the
                # station map at start (no fog-of-war "Unknown" door labels).
                known = [str(i) for i in (e.data.get("known_places") or []) if str(i).strip()]
                start = self.location(self.starting_location) if self.starting_location else None
                for dest_id in list((start.exits if start is not None else []) or []):
                    dest = str(dest_id or "").strip()
                    if dest and dest not in known:
                        known.append(dest)
                e.data["known_places"] = known
            c.entities[e.id] = e

        # Encounter enemies, instantiated as entities so attacks resolve.
        # (Triggering encounters *in play* is a later feature; for the thin slice
        # the combatants exist in the world graph.)
        for enc in self.encounters.values():
            for enemy in enc.enemies:
                eid = enemy.get("id") or f"enemy-{enemy.get('name', 'enemy')}"
                # Fold the target's damage resistances into one {tag: net_dc_shift} table
                # the situational gate reads: resist (+DC, harder to affect) and a raw
                # modifies (+DC), minus vulnerability (-DC, easier to affect).
                resist = dict(enemy.get("resist", {}) or {})
                resist.update(enemy.get("modifies", {}) or {})
                for _k, _v in (enemy.get("vuln", {}) or {}).items():
                    resist[_k] = resist.get(_k, 0) - int(_v)
                tier = str(enemy.get("tier") or enc.tier or "").strip().lower()
                # Prefer kit template id so codex / seen_enemies stay stable across scenarios.
                template = str(
                    enemy.get("template_id") or enemy.get("template") or ""
                ).strip()
                # Encounter note is the basic Enemies-tab blurb until intel grows.
                journal = str(enemy.get("journal") or enc.note or "").strip()
                trigger = str(enemy.get("trigger") or enc.trigger or "").strip()
                art = str(enemy.get("art") or "").strip()
                data = {
                    "hp": enemy.get("hp", 1),
                    "max_hp": enemy.get("hp", enemy.get("max_hp", 1)),
                    "ac": enemy.get("ac", 10),
                    "to_hit": enemy.get("to_hit", 0),
                    "damage": enemy.get("damage"),
                    **({"pool": int(enemy["pool"])} if enemy.get("pool") not in (None, "") else {}),
                    **({"soak": int(enemy["soak"])} if enemy.get("soak") not in (None, "") else {}),
                    "resist": resist,
                    "location": enc.location,
                    "encounter": enc.id,
                    "tier": tier,
                    **({"journal": journal} if journal else {}),
                    **({"trigger": trigger} if trigger else {}),
                    **({"template": template} if template else {}),
                    **({"art": art} if art else {}),
                    **({"hidden": bool(enemy.get("hidden"))} if snapshot is not None else {}),
                }
                table = enemy.get("attack_table")
                if isinstance(table, list) and table:
                    data["attack_table"] = [dict(row) for row in table if isinstance(row, dict)]
                if isinstance(enemy.get("attacks"), list) and enemy["attacks"]:
                    # Authored multi-attack enemy: the engine rolls attack_choice.die
                    # each time a blow is staged and plays the matching attack.
                    data["attacks"] = [dict(row) for row in enemy["attacks"] if isinstance(row, dict)]
                    pick_rule = enemy.get("attack_choice")
                    if isinstance(pick_rule, dict):
                        data["attack_choice"] = {
                            "die": str(pick_rule.get("die") or ""),
                            "table": [dict(row) for row in pick_rule.get("table") or []
                                      if isinstance(row, dict)],
                        }
                points = enemy.get("weak_points")
                if isinstance(points, list) and points:
                    # Dicebound marks: Look/Examine unlocks; aim applies ac_mod /
                    # vuln / damage_bonus / on_hit. Optional body_shot: glance.
                    data["weak_points"] = [dict(row) for row in points if isinstance(row, dict)]
                    body = str(enemy.get("body_shot") or "").strip().lower()
                    if body:
                        data["body_shot"] = body
                clocks = enemy.get("clocks")
                if isinstance(clocks, list) and clocks:
                    data["clocks"] = [dict(row) for row in clocks if isinstance(row, dict)]
                if runtime.get("kind") == "procedures":
                    # A book may open a foe's balance at a number it named itself.
                    data = {**(enemy.get("numbers") or {}), **data}
                c.entities[eid] = Entity(
                    id=eid, kind="enemy", name=enemy.get("name", "enemy"),
                    data=data,
                )

        # Quorum protocol state: Ledger / Frame / Pulse clock on a meta entity.
        if protocol is not None:
            from .engines import quorum as quorum_mod
            if "__quorum__" in c.entities:
                raise ValueError("__quorum__ is reserved for the Quorum protocol")
            cfg = self.raw.get("quorum") if isinstance(self.raw.get("quorum"), dict) else {}
            check = check_pin or (snapshot or {}).get("check") or {}
            frame = (check.get("spec") or {}).get("frame")
            seats = {e.id for e in c.entities.values() if e.kind == "pc"}
            seed_ledger = [
                {"id": f.id, "text": f.text, "source": "seed"} for f in c.facts
                if frame is None or (f.kind == "world" and
                                     (not f.known_by or seats.issubset(f.known_by)))
            ]
            # A built-in scenario may set its limit; Relay pins the profile limit.
            max_drift = None if snapshot else int(cfg.get("max_drift") or protocol.drift_gte)
            if frame is not None:
                max_drift = frame["drift_gte"]
                if frame["scenario_drift"]:
                    max_drift = int(cfg.get("max_drift") or max_drift)
            state = quorum_mod.empty_state(
                ticks=int(cfg.get("ticks") or quorum_mod.DEFAULT_TICKS),
                max_drift=max_drift,
                opacity=int(cfg.get("opacity") or quorum_mod.DEFAULT_OPACITY),
                ledger=seed_ledger,
                cache=cfg.get("cache") if isinstance(cfg.get("cache"), list) else [],
                protocol=protocol,
            )
            c.entities["__quorum__"] = Entity(
                id="__quorum__", kind="meta", name="Quorum", data=state,
            )

        if snapshot is not None:
            for ent in c.entities.values():
                if ent.kind in KERNEL_ACTOR_KINDS:
                    if snapshot["kind"] == "declarative" and snapshot["spec"]["host"] == kernels.HOST:
                        ent.data.update(kernels.initial_actor_state(snapshot["spec"], opposition=ent.kind != "pc"))
                    ref = ent.data.get("location")
                    location = self.location(ref) if isinstance(ref, str) else None
                    if location is not None:
                        ent.data["location"] = location.id
            if (
                pinned_runtime is None
                and snapshot.get("kind") == "procedures"
            ):
                from .procedure_sets import fill_kernel_starts
                from .systems import profile_for
                from .contract import digest_of
                spec = (profile_for(self.ruleset).get("kernels")
                        if snapshot.get("document") else None)
                if isinstance(spec, dict) and spec.get("host") == kernels.HOST:
                    fill_kernel_starts(snapshot["document"], spec, c.entities.values())
                    snapshot["digest"] = digest_of(snapshot["document"])
                    c.runtime = snapshot

        # Relationship edges: an NPC's 'reacts_to' field becomes a queryable graph
        # edge, so Halven -> (rescued_wren) can be traversed by the DM. This is the
        # minimal "living world graph" the concept describes — a guard whose reaction
        # depends on a past rescue linked through his sister.
        for npc in self.npcs.values():
            for react in npc.reacts_to:
                c.edges.append(Edge(src=npc.id, dst=react, relation="reacts_to",
                                   data={"note": "attitude shifts if this fact is present"}))

        # Places, containment, and held items become edges so a later walk can
        # say what a person has reached. The engine is still what reveals a node.
        from .graph import index_world
        index_world(c)

        # Seeded case variant (lodgings + chapel key placement). Dice seed picks A/B/C.
        self._apply_case_variant(c, seed=seed)

        return c

    def _apply_case_variant(self, c: "Any", *, seed: int | None) -> None:
        """Keep only the active variant's clues; record lodging on a gm_secret fact."""
        variants = {}
        if isinstance(self.raw, dict):
            variants = dict(self.raw.get("case_variants") or {})
        if not variants:
            return
        keys = sorted(variants.keys())
        pick = keys[(0 if seed is None else int(seed)) % len(keys)]
        meta = dict(variants.get(pick) or {})
        from .state import Fact
        lodging = str(meta.get("lodging") or "")
        c.facts.append(Fact(
            id="case-variant",
            kind="gm_secret",
            text=f"variant={pick};lodging={lodging}",
            known_by=[],
        ))

        def _variant_list(ent) -> list:
            raw = ent.data.get("variant")
            if raw is None:
                return []
            if isinstance(raw, (list, tuple)):
                return [str(x) for x in raw]
            return [str(raw)]

        drop = []
        for eid, ent in list(c.entities.items()):
            if ent.kind != "object":
                continue
            variants_for = _variant_list(ent)
            if not variants_for:
                continue
            if pick not in variants_for:
                drop.append(eid)
        for eid in drop:
            c.entities.pop(eid, None)

        # Canonical chapel key: move the surviving variant copy onto chapel-gate-key.
        renamed_from = None
        for eid, ent in list(c.entities.items()):
            if ent.kind != "object":
                continue
            alias = str(ent.data.get("alias_id") or "").strip()
            if alias != "chapel-gate-key":
                continue
            ent.data.pop("alias_id", None)
            ent.data.pop("variant", None)
            if eid != alias:
                renamed_from = eid
                ent.id = alias
                c.entities[alias] = ent
                c.entities.pop(eid, None)
            break
        if renamed_from:
            for e in c.edges:
                if e.src == renamed_from:
                    e.src = "chapel-gate-key"
                if e.dst == renamed_from:
                    e.dst = "chapel-gate-key"
        # Drop edges that still point at removed variant items.
        c.edges = [
            e for e in c.edges
            if e.src not in drop and e.dst not in drop
        ]

    @classmethod
    def from_dict(cls, data: dict) -> "Scenario":
        # Keep the rows the document already wrote. A template_id is a
        # reference, not permission to copy kit fields or invent a name.
        if not isinstance(data, dict):
            raise ValueError("scenario document is not a mapping")
        data = deepcopy(data)

        def idx(table):
            out = {}
            for row in table or []:
                key = row.get("id") or row.get("name")
                if not key:
                    raise ValueError(f"row missing id/name: {row!r}")
                out[key] = row
            return out

        def authored_name(row: dict) -> str:
            name = row.get("name")
            if name is None:
                return ""
            return str(name)

        def ambience_fields(row: dict) -> tuple[str, list]:
            """Primary bed + optional stacked layers from authored YAML."""
            primary = ""
            layers: list = []
            raw = row.get("ambience")
            if isinstance(raw, list) and raw:
                first = raw[0]
                if isinstance(first, dict):
                    primary = str(first.get("file") or first.get("name") or "").strip()
                else:
                    primary = str(first or "").strip()
                layers = list(raw[1:])
            else:
                primary = str(raw or "").strip()
            extra = row.get("ambience_layers")
            if isinstance(extra, list) and extra:
                layers = list(extra)
            return primary, layers

        _npc_fields = ("id", "name", "personality", "motivations",
                       "knowledge", "relationships", "reacts_to")
        npcs = {k: NPC(id=v.get("id", k), name=authored_name(v),
                       personality=v.get("personality", ""),
                       motivations=v.get("motivations", ""),
                       knowledge=_as_list(v.get("knowledge")),
                       relationships=_as_list(v.get("relationships")),
                       reacts_to=_as_list(v.get("reacts_to", [])),
                       data={kk: vv for kk, vv in v.items() if kk not in _npc_fields})
                for k, v in idx(data.get("npcs", {})).items()}
        locations = {}
        for k, v in idx(data.get("locations", {})).items():
            amb, layers = ambience_fields(v)
            locations[k] = Location(
                id=v.get("id", k), name=authored_name(v),
                description=v.get("description", "") or v.get("text", ""),
                exits=v.get("exits", []),
                modifies=v.get("modifies", {}) or {},
                features=list(v.get("features") or []),
                environment=str(v.get("environment", "") or "").strip().lower(),
                draws=str(v.get("draws") or ""),
                clock=list(v.get("clock") or []),
                ambience=amb,
                ambience_layers=layers,
                ambience_gain=optional_gain(v.get("ambience_gain")),
                music=str(v.get("music") or "").strip(),
                music_gain=optional_gain(v.get("music_gain")),
                surface=str(v.get("surface") or "").strip().lower(),
                art=str(v.get("art") or "").strip(),
            )
        items = {k: Item(id=v.get("id", k), name=authored_name(v),
                         kind=str(v.get("kind") or ""), effect=v.get("effect"),
                         abilities=v.get("abilities", []),
                         light=int(v.get("light", 0) or 0),
                         data={kk: vv for kk, vv in v.items()
                               if kk not in ("id", "name", "kind", "effect", "abilities", "light")})
                 for k, v in idx(data.get("items", {})).items()}
        encounters = {k: Encounter(id=v.get("id", k), name=authored_name(v),
                                   trigger=v.get("trigger"), location=v.get("location"),
                                   enemies=v.get("enemies", []), reward=v.get("reward"),
                                   note=v.get("note", ""),
                                   tier=str(v.get("tier") or "").strip().lower())
                     for k, v in idx(data.get("encounters", {})).items()}
        journal = data.get("journal") or []
        if not isinstance(journal, list):
            journal = []
        return cls(
            id=str(data.get("id") or ""),
            title=str(data.get("title") or ""),
            ruleset=str(data.get("ruleset") or "").strip().lower(),
            description=data.get("description", ""),
            starting_location=data.get("starting_location", ""),
            setup=data.get("setup", ""),
            voice=str(data.get("voice") or "").strip(),
            npcs=npcs, locations=locations, items=items, encounters=encounters,
            objectives=data.get("objectives", []), facts=data.get("facts", []),
            party=data.get("party", []),
            reactions=data.get("reactions", []),
            verb_phase=data.get("verb_phase") or {},
            journal=journal,
            raw=data,
        )


def load_scenario(path: str) -> Scenario:
    """Load a scenario from a YAML or JSON file through the Rust reader."""
    from .content_import import import_path

    report = import_path(path)
    if not report.get("ok"):
        diagnostics = report.get("diagnostics") or []
        detail = "; ".join(
            f"{row.get('path') or '/'}: {row.get('message') or row.get('code') or 'refused'}"
            for row in diagnostics
        ) or "the Rust reader refused this file"
        raise ValueError(f"Scenario file {path!r} was not imported. {detail}")
    data = report.get("document")
    if not isinstance(data, dict):
        raise ValueError(f"Scenario file {path!r} did not parse to a mapping")
    return Scenario.from_dict(data)
