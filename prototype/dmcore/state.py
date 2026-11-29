"""Authoritative, persistent world state — the SQLite graph baseline.

This is the "simple SQLite implementation" the concept says to evaluate Mnestic
against (open question O-012). It is a deliberately lightweight graph:

    entities  characters, objects, locations, factions, enemies, ...
    edges     relationships between entities (e.g. guard -> sister -> "was rescued")
    facts     world truth / character knowledge / GM-only secrets / uncertain signals
    roll_log  every validated roll, append-only
    event_log every consequential change, append-only

**The store is the source of truth. Only the engine writes to it, and every
write is validated and logged.** The AI DM never writes here directly.
"""
from __future__ import annotations

import json
import sqlite3
import time
import uuid
from dataclasses import dataclass, field, asdict
from typing import Optional


def now() -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def new_id(prefix: str = "e") -> str:
    return f"{prefix}_{uuid.uuid4().hex[:12]}"


# --------------------------------------------------------------------------- #
# In-memory model
# --------------------------------------------------------------------------- #
@dataclass
class Entity:
    id: str
    kind: str  # pc | npc | object | location | faction | enemy
    name: str
    data: dict = field(default_factory=dict)

    # --- common character fields, as convenience accessors ---
    @property
    def hp(self) -> "int | None":
        return self.data.get("hp")

    @property
    def max_hp(self) -> "int | None":
        return self.data.get("max_hp", self.data.get("hp"))

    @property
    def ac(self) -> "int | None":
        return self.data.get("ac")

    @property
    def inventory(self) -> list:
        return self.data.get("inventory", [])

    @property
    def conditions(self) -> list:
        return self.data.get("conditions", [])

    def alive(self) -> bool:
        return self.hp is None or self.hp > 0

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class Edge:
    src: str
    dst: str
    relation: str
    data: dict = field(default_factory=dict)

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class Fact:
    id: str
    kind: str  # world | character | gm_secret | uncertain
    text: str
    known_by: list = field(default_factory=list)  # entity ids that know this

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class RollRecord:
    id: str
    campaign_id: str
    ts: str
    actor: str
    formula: str
    total: int
    dice: list
    modifier: int = 0
    purpose: str = ""
    outcome: "str | None" = None  # "hit" | "miss" | "success" | "fail" | ...

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class EventRecord:
    id: str
    campaign_id: str
    ts: str
    type: str  # damage | heal | item_transfer | objective | move | condition | ...
    payload: dict = field(default_factory=dict)

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class Campaign:
    id: str
    scenario_id: str
    ruleset: str
    status: str = "active"
    created_at: str = field(default_factory=now)
    updated_at: str = field(default_factory=now)
    current_location: "str | None" = None
    objectives: dict = field(default_factory=dict)  # name -> {status, ...}
    entities: dict = field(default_factory=dict)  # id -> Entity
    edges: list = field(default_factory=list)
    facts: list = field(default_factory=list)
    roll_log: list = field(default_factory=list)
    event_log: list = field(default_factory=list)

    # -- lookups --
    def entity(self, ref: str) -> "Entity | None":
        """Find by id, or by (case-insensitive) name."""
        if ref in self.entities:
            return self.entities[ref]
        key = ref.lower()
        for e in self.entities.values():
            if e.name.lower() == key:
                return e
        return None

    def touch(self) -> None:
        self.updated_at = now()

    # -- a timestamp-free signature, for the save/resume test --
    def state_signature(self) -> dict:
        return {
            "id": self.id,
            "scenario_id": self.scenario_id,
            "ruleset": self.ruleset,
            "status": self.status,
            "current_location": self.current_location,
            "objectives": {k: dict(v) for k, v in self.objectives.items()},
            "entities": {e.id: e.to_dict() for e in self.entities.values()},
            "edges": sorted((e.to_dict() for e in self.edges), key=lambda e: (e["src"], e["dst"], e["relation"])),
            "facts": sorted((f.to_dict() for f in self.facts), key=lambda f: f["id"]),
            "rolls": sorted((r.to_dict() for r in self.roll_log), key=lambda r: r["id"]),
            "events": sorted((ev.to_dict() for ev in self.event_log), key=lambda ev: ev["id"]),
        }

    def to_dict(self) -> dict:
        return asdict(self)


# --------------------------------------------------------------------------- #
# Persistent store
# --------------------------------------------------------------------------- #
class StateStore:
    """A SQLite-backed persistent store. The source of truth for a campaign.

    Open the same path twice to *resume*; the campaign is fully reconstructable
    from its rows. ``save`` is idempotent (INSERT OR IGNORE on append-only logs,
    full rewrite of mutable rows), so closing and reopening recovers exactly.
    """

    def __init__(self, path: str = ":memory:") -> None:
        self.path = path
        # The phone server handles one request at a time (single-threaded), so writes
        # are serialised. The flag lets a test harness drive the server from another
        # thread without tripping sqlite3's creator-thread check.
        self.conn = sqlite3.connect(path, check_same_thread=False)
        self.conn.row_factory = sqlite3.Row
        if path != ":memory:":
            self.conn.execute("PRAGMA journal_mode=WAL")
        self.conn.execute("PRAGMA foreign_keys=ON")
        self._create()

    def _create(self) -> None:
        c = self.conn
        c.executescript(
            """
            CREATE TABLE IF NOT EXISTS campaigns (
                id            TEXT PRIMARY KEY,
                scenario_id   TEXT NOT NULL,
                ruleset       TEXT NOT NULL,
                status        TEXT NOT NULL DEFAULT 'active',
                created_at    TEXT NOT NULL,
                updated_at    TEXT NOT NULL,
                current_location TEXT,
                objectives    TEXT NOT NULL DEFAULT '{}'
            );
            CREATE TABLE IF NOT EXISTS entities (
                id          TEXT NOT NULL,
                campaign_id TEXT NOT NULL,
                kind        TEXT NOT NULL,
                name        TEXT NOT NULL,
                data        TEXT NOT NULL DEFAULT '{}',
                PRIMARY KEY (id, campaign_id)
            );
            CREATE TABLE IF NOT EXISTS edges (
                campaign_id TEXT NOT NULL,
                src         TEXT NOT NULL,
                dst         TEXT NOT NULL,
                relation    TEXT NOT NULL,
                data        TEXT NOT NULL DEFAULT '{}',
                PRIMARY KEY (campaign_id, src, dst, relation)
            );
            CREATE TABLE IF NOT EXISTS facts (
                id          TEXT NOT NULL,
                campaign_id TEXT NOT NULL,
                kind        TEXT NOT NULL,
                text        TEXT NOT NULL,
                known_by    TEXT NOT NULL DEFAULT '[]',
                PRIMARY KEY (id, campaign_id)
            );
            CREATE TABLE IF NOT EXISTS roll_log (
                id          TEXT PRIMARY KEY,
                campaign_id TEXT NOT NULL,
                ts          TEXT NOT NULL,
                actor       TEXT NOT NULL,
                formula     TEXT NOT NULL,
                total       INTEGER NOT NULL,
                dice        TEXT NOT NULL DEFAULT '[]',
                modifier    INTEGER NOT NULL DEFAULT 0,
                purpose     TEXT NOT NULL DEFAULT '',
                outcome     TEXT
            );
            CREATE TABLE IF NOT EXISTS event_log (
                id          TEXT PRIMARY KEY,
                campaign_id TEXT NOT NULL,
                ts          TEXT NOT NULL,
                type        TEXT NOT NULL,
                payload     TEXT NOT NULL DEFAULT '{}'
            );
            """
        )
        c.commit()

    # -- campaign metadata --
    def create_campaign(self, c: Campaign) -> str:
        c.touch()
        self.conn.execute(
            """INSERT INTO campaigns
               (id, scenario_id, ruleset, status, created_at, updated_at, current_location, objectives)
               VALUES (?,?,?,?,?,?,?,?)
               ON CONFLICT(id) DO UPDATE SET
                 status=excluded.status, updated_at=excluded.updated_at,
                 current_location=excluded.current_location, objectives=excluded.objectives""",
            (c.id, c.scenario_id, c.ruleset, c.status, c.created_at, c.updated_at,
             c.current_location, json.dumps(c.objectives)),
        )
        self._upsert_entities(c)
        self.conn.commit()
        return c.id

    def _upsert_entities(self, c: Campaign) -> None:
        for e in c.entities.values():
            self.conn.execute(
                """INSERT INTO entities (id, campaign_id, kind, name, data)
                   VALUES (?,?,?,?,?)
                   ON CONFLICT(id, campaign_id) DO UPDATE SET
                     kind=excluded.kind, name=excluded.name, data=excluded.data""",
                (e.id, c.id, e.kind, e.name, json.dumps(e.data)),
            )
        for e in c.edges:
            self.conn.execute(
                """INSERT INTO edges (campaign_id, src, dst, relation, data)
                   VALUES (?,?,?,?,?)
                   ON CONFLICT(campaign_id, src, dst, relation)
                   DO UPDATE SET data=excluded.data""",
                (c.id, e.src, e.dst, e.relation, json.dumps(e.data or {})),
            )
        for f in c.facts:
            self.conn.execute(
                """INSERT INTO facts (id, campaign_id, kind, text, known_by)
                   VALUES (?,?,?,?,?)
                   ON CONFLICT(id, campaign_id) DO UPDATE SET
                     kind=excluded.kind, text=excluded.text, known_by=excluded.known_by""",
                (f.id, c.id, f.kind, f.text, json.dumps(f.known_by)),
            )
        for r in c.roll_log:
            self.conn.execute(
                """INSERT OR IGNORE INTO roll_log
                   (id, campaign_id, ts, actor, formula, total, dice, modifier, purpose, outcome)
                   VALUES (?,?,?,?,?,?,?,?,?,?)""",
                (r.id, c.id, r.ts, r.actor, r.formula, r.total, json.dumps(r.dice),
                 r.modifier, r.purpose, r.outcome),
            )
        for ev in c.event_log:
            self.conn.execute(
                """INSERT OR IGNORE INTO event_log
                   (id, campaign_id, ts, type, payload) VALUES (?,?,?,?,?)""",
                (ev.id, c.id, ev.ts, ev.type, json.dumps(ev.payload)),
            )

    def save(self, c: Campaign) -> None:
        """Persist a campaign (idempotent). This is 'save' in save/resume."""
        c.touch()
        self.create_campaign(c)

    def load_campaign(self, campaign_id: str) -> Campaign:
        """Reconstruct a campaign from its rows. This is 'resume'."""
        row = self.conn.execute("SELECT * FROM campaigns WHERE id=?", (campaign_id,)).fetchone()
        if not row:
            raise KeyError(f"No campaign {campaign_id!r} in {self.path}")
        c = Campaign(
            id=row["id"],
            scenario_id=row["scenario_id"],
            ruleset=row["ruleset"],
            status=row["status"],
            created_at=row["created_at"],
            updated_at=row["updated_at"],
            current_location=row["current_location"],
            objectives=json.loads(row["objectives"] or "{}"),
        )
        for e in self.conn.execute(
            "SELECT * FROM entities WHERE campaign_id=? ORDER BY id", (campaign_id,)
        ):
            c.entities[e["id"]] = Entity(
                id=e["id"], kind=e["kind"], name=e["name"], data=json.loads(e["data"] or "{}")
            )
        for e in self.conn.execute(
            "SELECT * FROM edges WHERE campaign_id=? ORDER BY src, dst, relation",
            (campaign_id,)
        ):
            c.edges.append(Edge(e["src"], e["dst"], e["relation"], json.loads(e["data"] or "{}")))
        for f in self.conn.execute(
            "SELECT * FROM facts WHERE campaign_id=? ORDER BY id", (campaign_id,)
        ):
            c.facts.append(Fact(f["id"], f["kind"], f["text"], json.loads(f["known_by"] or "[]")))
        for r in self.conn.execute(
            "SELECT * FROM roll_log WHERE campaign_id=? ORDER BY rowid", (campaign_id,)
        ):
            c.roll_log.append(
                RollRecord(
                    id=r["id"], campaign_id=r["campaign_id"], ts=r["ts"], actor=r["actor"],
                    formula=r["formula"], total=r["total"], dice=json.loads(r["dice"] or "[]"),
                    modifier=r["modifier"], purpose=r["purpose"], outcome=r["outcome"],
                )
            )
        for ev in self.conn.execute(
            "SELECT * FROM event_log WHERE campaign_id=? ORDER BY rowid", (campaign_id,)
        ):
            c.event_log.append(
                EventRecord(id=ev["id"], campaign_id=ev["campaign_id"], ts=ev["ts"],
                            type=ev["type"], payload=json.loads(ev["payload"] or "{}"))
            )
        return c

    def list_campaigns(self) -> list[dict]:
        rows = self.conn.execute(
            "SELECT id, scenario_id, ruleset, status, updated_at FROM campaigns ORDER BY updated_at DESC"
        ).fetchall()
        return [dict(r) for r in rows]

    def close(self) -> None:
        self.conn.close()

    def __enter__(self) -> "StateStore":
        return self

    def __exit__(self, *exc) -> None:
        self.close()
