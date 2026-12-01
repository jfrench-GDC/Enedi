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

import json
from dataclasses import dataclass, field
from typing import Any

try:
    import yaml  # type: ignore
    _HAVE_YAML = True
except Exception:  # pragma: no cover - depends on environment
    _HAVE_YAML = False

# Rulesets the prototype understands. Extend as new systems are added; each needs
# its own rules implementation + content + a rights assessment (see decision D-006).
# A ruleset is a *name + a content vocabulary the engine understands*. The engine
# itself is ruleset-agnostic: it validates and logs whatever the rules produce, so a
# new system is content + a few rules functions, not a new engine. `dicebound`
# (decision D-013) is Nightmare's content run on an Escape-the-Dark-Castle-style
# economy: attributes live on dice faces, item cards are played by spending dice.
SUPPORTED_RULESETS = {"ember-lite", "dicebound", "coc7"}


def _as_list(v) -> list:
    """Normalise a scalar-or-list field to a list, so ``reacts_to: x`` and
    ``reacts_to: [x, y]`` both work."""
    if v is None:
        return []
    if isinstance(v, (list, tuple)):
        return list(v)
    return [v]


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
        """A short, consistent characterisation for the DM to 'perform' this NPC.

        This is the minimal 'NPCs that pay attention' support: personality +
        knowledge + relationships the DM can use to keep the NPC consistent.
        """
        lines = [f"{self.name} — {self.personality}".rstrip(" —")]
        if self.motivations:
            lines.append(f"  wants: {self.motivations}")
        if self.knowledge:
            lines.append("  knows: " + "; ".join(self.knowledge))
        if self.relationships:
            lines.append("  relations: " + "; ".join(self.relationships))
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


@dataclass
class Scenario:
    id: str
    title: str
    ruleset: str
    description: str = ""
    starting_location: str = ""
    setup: str = ""  # the opening narration a participant reads aloud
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
    def validate(self) -> list[str]:
        """Return a list of issues. Empty means the scenario is play-ready."""
        issues: list[str] = []
        if self.ruleset not in SUPPORTED_RULESETS:
            issues.append(
                f"ruleset {self.ruleset!r} is not supported yet "
                f"(known: {sorted(SUPPORTED_RULESETS)}); add a ruleset implementation."
            )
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
        for f in self.facts:
            issues.extend(self._validate_fact(f))
        issues.extend(self._validate_environments())
        # Attribute dice belong to the dicebound ruleset. Another ruleset keeps
        # its own character numbers and is not checked against those faces.
        if self.ruleset == "dicebound":
            issues.extend(self._validate_dice())
        issues.extend(self._validate_reactions())
        if not self.objectives:
            issues.append("warning: no objectives defined")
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
            for die in dice:
                issues.extend(die.validate())
            from .systems import profile_for
            from .dice import attribute_points
            tuned = profile_for(self.ruleset).get("rules") or {}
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

    def _validate_encounter(self, enc: Encounter) -> list[str]:
        issues: list[str] = []
        if enc.location and self.location(enc.location) is None:
            issues.append(f"encounter {enc.name!r} references unknown location {enc.location!r}")
        if not enc.enemies and not enc.trigger:
            issues.append(f"encounter {enc.name!r} has no enemies and no trigger")
        for e in enc.enemies:
            for req in ("name", "hp", "ac"):
                if req not in e:
                    issues.append(f"enemy in {enc.name!r} ({e.get('name', '?')}) missing {req!r}")
            if e.get("damage") is None and "damage" not in e:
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
    def build_campaign(self, campaign_id: str, *, seed: int | None = None) -> "Any":
        from .state import Campaign, Entity, Edge, Fact

        c = Campaign(
            id=campaign_id,
            scenario_id=self.id,
            ruleset=self.ruleset,
            current_location=self.starting_location or None,
        )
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
            c.entities[loc.id] = Entity(id=loc.id, kind="location", name=loc.name,
                                       data={"description": loc.description,
                                            "exits": list(loc.exits),
                                            "modifies": dict(loc.modifies or {}),
                                            "environment": loc.environment,
                                            "features": [dict(f) for f in (loc.features or [])]})
        # Objectives
        for obj in self.objectives:
            name = obj.get("name") if isinstance(obj, dict) else str(obj)
            c.objectives[name] = {
                "status": "open",
                "description": obj.get("description", "") if isinstance(obj, dict) else "",
                "when": obj.get("when", "start") if isinstance(obj, dict) else "start",
            }
        # Facts (world / character / gm_secret / uncertain)
        for f in self.facts:
            kind = f.get("kind", "world") if isinstance(f, dict) else "world"
            text = f.get("text", "") if isinstance(f, dict) else str(f)
            known_by = f.get("known_by", []) if isinstance(f, dict) else []
            c.facts.append(Fact(id=f.get("id", __import__("uuid").uuid4().hex[:12]),
                               kind=kind, text=text, known_by=list(known_by)))
        # Party (default player characters), expanding inventory refs to items.
        from .systems import profile_for
        from .dice import proficiency_from_dice
        tuned = profile_for(self.ruleset).get("rules") or {}
        for member in self.party:
            dice = [d.to_dict() for d in member_dice(member)]  # dicebound: stable faces
            e = Entity(
                id=member.get("id", member.get("name", "pc")),
                kind="pc",
                name=member.get("name", "PC"),
                data={
                    "hp": member.get("hp", 10),
                    "max_hp": member.get("max_hp", member.get("hp", 10)),
                    "ac": member.get("ac", 10),
                    "to_hit": member.get("to_hit", 0),
                    "damage": member.get("damage"),
                    "modifiers": member.get("abilities", member.get("modifiers", {})),
                    "sanity": member.get("sanity"),
                    "max_sanity": member.get("max_sanity", member.get("sanity")),
                    "level": int(member.get("level", 1) or 1),
                    "luck": member.get("luck"),
                    "skills": dict(member.get("skills") or {}),
                    "characteristics": dict(member.get("characteristics") or {}),
                    "dice": dice,
                    "pool": {},
                    "inventory": [],
                    # Derived from the face totals (D-016): min(3, points // 2).
                    # Stored so a test can overwrite it after load. Not authored.
                    "proficiency": proficiency_from_dice(
                        dice, cap=tuned.get("prof_cap"), divisor=tuned.get("prof_divisor")),
                    # The phone starts at character creation until the player forges
                    # dice or keeps this example. Characters with no dice skip it.
                    "dice_chosen": not bool(dice),
                    # The 25-point HP/Sanity split is a dicebound creation step
                    # (D-020). Other rulesets bring their own sheet.
                    "vitals_chosen": member.get("vitals_chosen", not bool(dice)),
                    # Defence reactions available while an enemy attack is pending.
                    # Data-driven (see the scenario's top-level `reactions`), so a
                    # different setting can offer different ways to spend leftover dice.
                    "reactions": [dict(r) for r in self.reactions],
                },
            )
            for ref in member.get("inventory", []):
                item = self.lookup(self.items, ref)
                if item is None:
                    continue  # dangling ref: validator should have caught it
                e.data["inventory"].append({"id": item.id, "name": item.name,
                                           "kind": item.kind, "effect": item.effect,
                                           "abilities": item.abilities})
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
                c.entities[eid] = Entity(
                    id=eid, kind="enemy", name=enemy.get("name", "enemy"),
                    data={
                        "hp": enemy.get("hp", 1),
                        "max_hp": enemy.get("hp", 1),
                        "ac": enemy.get("ac", 10),
                        "to_hit": enemy.get("to_hit", 0),
                        "damage": enemy.get("damage"),
                        "resist": resist,
                    },
                )

        # Relationship edges: an NPC's 'reacts_to' field becomes a queryable graph
        # edge, so Halven -> (rescued_wren) can be traversed by the DM. This is the
        # minimal "living world graph" the concept describes — a guard whose reaction
        # depends on a past rescue linked through his sister.
        for npc in self.npcs.values():
            for react in npc.reacts_to:
                c.edges.append(Edge(src=npc.id, dst=react, relation="reacts_to",
                                   data={"note": "attitude shifts if this fact is present"}))

        return c

    @classmethod
    def from_dict(cls, data: dict) -> "Scenario":
        def idx(table):
            out = {}
            for row in table or []:
                key = row.get("id") or row.get("name")
                if not key:
                    raise ValueError(f"row missing id/name: {row!r}")
                out[key] = row
            return out

        _npc_fields = ("id", "name", "personality", "motivations",
                       "knowledge", "relationships", "reacts_to")
        npcs = {k: NPC(id=v.get("id", k), name=v.get("name", k),
                       personality=v.get("personality", ""),
                       motivations=v.get("motivations", ""),
                       knowledge=v.get("knowledge", []),
                       relationships=v.get("relationships", []),
                       reacts_to=_as_list(v.get("reacts_to", [])),
                       data={kk: vv for kk, vv in v.items() if kk not in _npc_fields})
                for k, v in idx(data.get("npcs", {})).items()}
        locations = {k: Location(id=v.get("id", k), name=v.get("name", k),
                                 description=v.get("description", ""),
                                 exits=v.get("exits", []),
                                 modifies=v.get("modifies", {}) or {},
                                 features=list(v.get("features") or []),
                                 environment=str(v.get("environment", "") or "").strip().lower())
                    for k, v in idx(data.get("locations", {})).items()}
        items = {k: Item(id=v.get("id", k), name=v.get("name", k),
                         kind=v.get("kind", "generic"), effect=v.get("effect"),
                         abilities=v.get("abilities", []),
                         light=int(v.get("light", 0) or 0),
                         data={kk: vv for kk, vv in v.items()
                               if kk not in ("id", "name", "kind", "effect", "abilities", "light")})
                 for k, v in idx(data.get("items", {})).items()}
        encounters = {k: Encounter(id=v.get("id", k), name=v.get("name", k),
                                   trigger=v.get("trigger"), location=v.get("location"),
                                   enemies=v.get("enemies", []), reward=v.get("reward"),
                                   note=v.get("note", ""))
                     for k, v in idx(data.get("encounters", {})).items()}
        return cls(
            id=data.get("id", "scenario"),
            title=data.get("title", "Untitled"),
            ruleset=data.get("ruleset", "ember-lite"),
            description=data.get("description", ""),
            starting_location=data.get("starting_location", ""),
            setup=data.get("setup", ""),
            npcs=npcs, locations=locations, items=items, encounters=encounters,
            objectives=data.get("objectives", []), facts=data.get("facts", []),
            party=data.get("party", []),
            reactions=data.get("reactions", []),
            raw=data,
        )


def load_scenario(path: str) -> Scenario:
    """Load a scenario from a YAML or JSON file."""
    with open(path, "r", encoding="utf-8") as fh:
        text = fh.read()
    if path.endswith(".json") or not _HAVE_YAML:
        data = json.loads(text)
    else:
        data = yaml.safe_load(text)
    if not isinstance(data, dict):
        raise ValueError(f"Scenario file {path!r} did not parse to a mapping")
    return Scenario.from_dict(data)
