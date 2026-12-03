"""Authoritative, persistent world state — the SQLite graph baseline.

SQLite remains the engine source of truth. A Mnestic mirror dual-writes the
campaign graph for Datalog evidence packs and NPC knowledge ceilings (D-002b /
O-012). It is a deliberately lightweight graph:

    entities  characters, objects, locations, factions, enemies, ...
    edges     relationships between entities (e.g. guard -> sister -> "was rescued")
    facts     world truth / character knowledge / GM-only secrets / uncertain signals
    roll_log     every validated roll (outcome may update after the fact)
    event_log    every consequential change, append-only
    utterances   speech memory (graph spine P0); rewritten to match memory

**The store is the source of truth. Only the engine writes to it, and every
write is validated and logged.** The AI DM never writes here directly.
Mutable graph rows (entities / edges / facts) are delete-aware on save.
"""
from __future__ import annotations

import hashlib
import json
import sqlite3
import time
import uuid
from copy import deepcopy
from dataclasses import dataclass, field, asdict
from typing import Optional

KERNEL_ACTOR_KINDS = frozenset({"pc", "npc", "enemy"})


def now() -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def new_id(prefix: str = "e") -> str:
    return f"{prefix}_{uuid.uuid4().hex[:12]}"


def _spec_digest(spec: dict) -> str:
    canonical = json.dumps(spec, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    return hashlib.sha256(canonical.encode("ascii")).hexdigest()


def pin_declarative_runtime(spec: dict | None, revision: str | None) -> dict:
    """Capture a detached executable spec; its digest covers the spec, not the book."""
    from . import kernels

    if not isinstance(revision, str) or not revision:
        raise ValueError("An authored runtime must have a profile revision")
    spec = kernels.validate(spec)
    return {"kind": "declarative", "spec": spec, "revision": revision,
            "digest": _spec_digest(spec)}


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
        if "dead" in (self.conditions or []):
            return False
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
    # Speech memory (P0 graph spine): {id, role, who, text, ts}. Not engine SoT for legality.
    utterances: list = field(default_factory=list)
    # Authored hosts (pool/card or protocol) pin their executable spec.
    # Legacy built-ins, including Signal Accord, have no snapshot.
    runtime: "dict | None" = None

    def runtime_spec(self) -> "dict | None":
        """Verify and detach the pinned spec without consulting an authored profile."""
        from .systems import PROFILES

        builtin = self.ruleset in PROFILES
        if self.runtime is None:
            if builtin:
                return None
            raise ValueError(f"Ruleset {self.ruleset!r} has no pinned runtime")
        runtime = self.runtime
        if builtin or not isinstance(runtime, dict) or runtime.get("kind") != "declarative":
            raise ValueError(f"Invalid pinned runtime for {self.ruleset!r}")
        pinned = pin_declarative_runtime(runtime.get("spec"), runtime.get("revision"))
        if runtime.get("digest") != pinned["digest"]:
            raise ValueError(f"Pinned runtime digest does not match for {self.ruleset!r}")
        return pinned["spec"]

    # -- lookups --
    def entity(self, ref: str) -> "Entity | None":
        """Find by id, or by (case-insensitive) name."""
        if ref in self.entities:
            return self.entities[ref]
        key = ref.lower()
        for e in self.entities.values():
            # Feature nodes share the graph but are not characters or objects.
            # A name lookup stays on the thing a player can act on.
            if e.kind == "feature":
                continue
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
            "runtime": deepcopy(self.runtime),
            "status": self.status,
            "current_location": self.current_location,
            "objectives": {k: dict(v) for k, v in self.objectives.items()},
            "entities": {e.id: e.to_dict() for e in self.entities.values()},
            "edges": sorted((e.to_dict() for e in self.edges), key=lambda e: (e["src"], e["dst"], e["relation"])),
            "facts": sorted((f.to_dict() for f in self.facts), key=lambda f: f["id"]),
            "rolls": sorted((r.to_dict() for r in self.roll_log), key=lambda r: r["id"]),
            "events": sorted((ev.to_dict() for ev in self.event_log), key=lambda ev: ev["id"]),
            "utterances": list(self.utterances or []),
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

    def __init__(self, path: str = ":memory:", *, mirror=None,
                 mirror_path: "str | None" = None) -> None:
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
        # Dual-write: Mnestic mirrors the graph for Datalog evidence / knowledge.
        # SQLite remains the engine source of truth. Missing mnestic → no-op mirror.
        if mirror is not None:
            self.mirror = mirror
        else:
            from .mnestic_store import open_mirror
            if mirror_path is not None:
                mpath = mirror_path
            elif path and path != ":memory:":
                mpath = path + ".mnestic.db" if not path.endswith(".mnestic.db") else path
            else:
                mpath = ":memory:"
            self.mirror = open_mirror(mpath)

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
                objectives    TEXT NOT NULL DEFAULT '{}',
                runtime       TEXT
            );
            CREATE TABLE IF NOT EXISTS campaign_heads (
                slot        TEXT NOT NULL,
                scenario_id TEXT NOT NULL,
                campaign_id TEXT NOT NULL REFERENCES campaigns(id),
                PRIMARY KEY (slot, scenario_id)
            );
            CREATE TABLE IF NOT EXISTS table_transcripts (
                campaign_id TEXT PRIMARY KEY REFERENCES campaigns(id),
                contents TEXT NOT NULL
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
            CREATE TABLE IF NOT EXISTS utterances (
                id          TEXT PRIMARY KEY,
                campaign_id TEXT NOT NULL,
                ts          TEXT NOT NULL DEFAULT '',
                role        TEXT NOT NULL DEFAULT '',
                who         TEXT NOT NULL DEFAULT '',
                text        TEXT NOT NULL DEFAULT ''
            );
            """
        )
        if "runtime" not in {row["name"] for row in c.execute("PRAGMA table_info(campaigns)")}:
            c.execute("ALTER TABLE campaigns ADD COLUMN runtime TEXT")
        c.commit()

    # -- campaign metadata --
    def campaign_head(self, slot: str, scenario_id: str) -> str | None:
        row = self.conn.execute(
            "SELECT campaign_id FROM campaign_heads WHERE slot=? AND scenario_id=?",
            (slot, scenario_id),
        ).fetchone()
        return row["campaign_id"] if row else None

    def set_campaign_head(self, slot: str, scenario_id: str, campaign_id: str) -> None:
        with self.conn:
            self._write_campaign_head(slot, scenario_id, campaign_id)

    def _write_campaign_head(self, slot: str, scenario_id: str, campaign_id: str) -> None:
        self.conn.execute(
            """INSERT INTO campaign_heads (slot, scenario_id, campaign_id) VALUES (?, ?, ?)
               ON CONFLICT(slot, scenario_id) DO UPDATE SET campaign_id=excluded.campaign_id""",
            (slot, scenario_id, campaign_id),
        )

    def read_transcript(self, campaign_id: str) -> str | None:
        row = self.conn.execute(
            "SELECT contents FROM table_transcripts WHERE campaign_id=?", (campaign_id,),
        ).fetchone()
        return row["contents"] if row else None

    def _write_transcript(self, campaign_id: str, contents: str) -> None:
        self.conn.execute(
            """INSERT INTO table_transcripts (campaign_id, contents) VALUES (?, ?)
               ON CONFLICT(campaign_id) DO UPDATE SET contents=excluded.contents""",
            (campaign_id, contents),
        )

    def save_transcript(self, campaign_id: str, contents: str) -> None:
        with self.conn:
            self._write_transcript(campaign_id, contents)

    def create_campaign(
        self, c: Campaign, *, transcript: str | None = None, head_slot: str | None = None,
    ) -> str:
        with self.conn:
            runtime = json.dumps(c.runtime, sort_keys=True) if c.runtime is not None else None
            updated_at = now()
            write = self.conn.execute(
                """INSERT INTO campaigns
                   (id, scenario_id, ruleset, status, created_at, updated_at, current_location,
                    objectives, runtime)
                   VALUES (?,?,?,?,?,?,?,?,?)
                   ON CONFLICT(id) DO UPDATE SET
                     status=excluded.status, updated_at=excluded.updated_at,
                     current_location=excluded.current_location, objectives=excluded.objectives
                   WHERE campaigns.ruleset = excluded.ruleset
                     AND campaigns.runtime IS excluded.runtime""",
                (c.id, c.scenario_id, c.ruleset, c.status, c.created_at, updated_at,
                 c.current_location, json.dumps(c.objectives), runtime),
            )
            if not write.rowcount:
                raise ValueError("An existing campaign's ruleset and pinned runtime cannot change")
            self._upsert_entities(c)
            if transcript is not None:
                self._write_transcript(c.id, transcript)
            if head_slot is not None:
                self._write_campaign_head(head_slot, c.scenario_id, c.id)
        c.updated_at = updated_at
        self._mirror(c)
        return c.id

    def _mirror(self, c: Campaign) -> None:
        mirror = getattr(self, "mirror", None)
        if mirror is None:
            return
        try:
            mirror.replace_campaign(c)
        except Exception:
            # Mirror must never break engine saves.
            pass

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
        # Drop rows removed during play so they cannot resurrect on load_campaign.
        live_ids = set(c.entities)
        for row in self.conn.execute(
            "SELECT id FROM entities WHERE campaign_id=?", (c.id,)
        ):
            if row["id"] not in live_ids:
                self.conn.execute(
                    "DELETE FROM entities WHERE campaign_id=? AND id=?",
                    (c.id, row["id"]),
                )
        live_edges = {(e.src, e.dst, e.relation) for e in c.edges}
        for row in self.conn.execute(
            "SELECT src, dst, relation FROM edges WHERE campaign_id=?", (c.id,)
        ):
            key = (row["src"], row["dst"], row["relation"])
            if key not in live_edges:
                self.conn.execute(
                    "DELETE FROM edges WHERE campaign_id=? AND src=? AND dst=? AND relation=?",
                    (c.id, key[0], key[1], key[2]),
                )
        live_facts = {f.id for f in c.facts}
        for row in self.conn.execute(
            "SELECT id FROM facts WHERE campaign_id=?", (c.id,)
        ):
            if row["id"] not in live_facts:
                self.conn.execute(
                    "DELETE FROM facts WHERE campaign_id=? AND id=?",
                    (c.id, row["id"]),
                )
        for r in c.roll_log:
            self.conn.execute(
                """INSERT INTO roll_log
                   (id, campaign_id, ts, actor, formula, total, dice, modifier, purpose, outcome)
                   VALUES (?,?,?,?,?,?,?,?,?,?)
                   ON CONFLICT(id) DO UPDATE SET
                     outcome=excluded.outcome,
                     total=excluded.total,
                     dice=excluded.dice,
                     modifier=excluded.modifier,
                     purpose=excluded.purpose""",
                (r.id, c.id, r.ts, r.actor, r.formula, r.total, json.dumps(r.dice),
                 r.modifier, r.purpose, r.outcome),
            )
        for ev in c.event_log:
            self.conn.execute(
                """INSERT OR IGNORE INTO event_log
                   (id, campaign_id, ts, type, payload) VALUES (?,?,?,?,?)""",
                (ev.id, c.id, ev.ts, ev.type, json.dumps(ev.payload)),
            )
        # Speech memory: rewrite to match the in-memory list (capped by the server).
        self.conn.execute("DELETE FROM utterances WHERE campaign_id=?", (c.id,))
        for u in (c.utterances or []):
            if not isinstance(u, dict):
                continue
            uid = str(u.get("id") or "").strip()
            if not uid:
                continue
            self.conn.execute(
                """INSERT INTO utterances (id, campaign_id, ts, role, who, text)
                   VALUES (?,?,?,?,?,?)
                   ON CONFLICT(id) DO UPDATE SET
                     ts=excluded.ts, role=excluded.role,
                     who=excluded.who, text=excluded.text,
                     campaign_id=excluded.campaign_id""",
                (
                    uid, c.id,
                    str(u.get("ts") or ""),
                    str(u.get("role") or ""),
                    str(u.get("who") or ""),
                    str(u.get("text") or "")[:2000],
                ),
            )

    def save(self, c: Campaign) -> None:
        """Persist a campaign (idempotent). This is 'save' in save/resume."""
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
            runtime=json.loads(row["runtime"]) if row["runtime"] is not None else None,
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
        try:
            utt_rows = self.conn.execute(
                "SELECT * FROM utterances WHERE campaign_id=? ORDER BY rowid",
                (campaign_id,),
            )
        except sqlite3.OperationalError:
            utt_rows = []
        for u in utt_rows:
            c.utterances.append({
                "id": u["id"],
                "role": u["role"] or "",
                "who": u["who"] or "",
                "text": u["text"] or "",
                "ts": u["ts"] or "",
            })
        return c

    def list_campaigns(self) -> list[dict]:
        rows = self.conn.execute(
            "SELECT id, scenario_id, ruleset, status, updated_at FROM campaigns ORDER BY updated_at DESC"
        ).fetchall()
        return [dict(r) for r in rows]

    def close(self) -> None:
        mirror = getattr(self, "mirror", None)
        if mirror is not None:
            try:
                mirror.close()
            except Exception:
                pass
        self.conn.close()

    def __enter__(self) -> "StateStore":
        return self

    def __exit__(self, *exc) -> None:
        self.close()
