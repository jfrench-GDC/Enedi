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

Schema version is tracked with SQLite ``PRAGMA user_version`` (see
``SCHEMA_VERSION``). File-level backup/restore copies the sqlite DB plus the
optional ``*.mnestic.db`` sidecar (O-012 desktop backup drill).
"""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import sqlite3
import time
import uuid
from contextlib import contextmanager
from copy import deepcopy
from functools import wraps
from threading import RLock
from dataclasses import dataclass, field, asdict
from typing import Optional

KERNEL_ACTOR_KINDS = frozenset({"pc", "npc", "enemy"})

# Bump when applying structural migrations in ``StateStore._migrate``.
# Open stamps older (incl. pre-version) DBs forward; newer DBs refuse to open.
SCHEMA_VERSION = 4

_BACKUP_SQLITE_NAME = "campaign.sqlite"
_BACKUP_META_NAME = "backup_meta.json"


def now() -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def new_id(prefix: str = "e") -> str:
    return f"{prefix}_{uuid.uuid4().hex[:12]}"


def _spec_digest(spec: dict) -> str:
    canonical = json.dumps(spec, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    return hashlib.sha256(canonical.encode("ascii")).hexdigest()


def pin_declarative_runtime(spec: dict | None, revision: str | None, *,
                            executor=None, check=None) -> dict:
    """Capture a detached executable spec; its digest covers the spec, not the book."""
    from . import kernels

    if not isinstance(revision, str) or not revision:
        raise ValueError("An authored runtime must have a profile revision")
    spec = kernels.validate(spec)
    pin = {"kind": "declarative", "spec": spec, "revision": revision}
    if executor is not None:
        if executor != "rust" or spec["host"] != kernels.HOST:
            raise ValueError("Invalid kernel executor")
        pin["executor"] = executor
    if check is not None:
        if spec["host"] != kernels.PROTOCOL_HOST:
            raise ValueError("Invalid check host")
        pin["check"] = check
    pin["digest"] = _spec_digest(pin if executor is not None or check is not None else spec)
    return pin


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
    # Playtest Stats provenance (optional on legacy rows).
    play_source: str = "unknown"  # human | cursor | scripted | unknown
    scenario_revision: "str | None" = None
    seed: "int | None" = None
    deterministic: bool = True
    # The campaign roller's generator, so a reload continues the same faces.
    roller_state: "dict | None" = None

    procedure_state: dict = field(default_factory=dict)

    def runtime_spec(self) -> "dict | None":
        """Verify and detach the pinned spec without consulting an authored profile."""
        from .systems import PROFILES, profile_for

        if isinstance(self.runtime, dict) and self.runtime.get("kind") == "checks":
            spec = self.runtime.get("spec")
            if (self.runtime.get("executor") != "rust" or not isinstance(spec, dict)
                    or spec.get("ruleset") != self.ruleset or self.runtime.get("digest") != _spec_digest(spec)):
                raise ValueError("Invalid pinned check program")
            nested = self.runtime.get("procedures")
            if nested is not None:
                from .procedure_play import pin
                if (not isinstance(nested, dict)
                        or pin(nested.get("document"), nested.get("revision")) != nested):
                    raise ValueError("Pinned procedure digest does not match")
            return None
        builtin = self.ruleset in PROFILES
        if not builtin and isinstance(self.runtime, dict) and self.runtime.get("kind") == "procedures":
            from .procedure_play import pin
            if pin(self.runtime.get("document"), self.runtime.get("revision")) != self.runtime:
                raise ValueError("Pinned procedure digest does not match")
            # The kernels host only receives kernel specifications.
            return None
        authored = (
            not builtin
            and profile_for(self.ruleset).get("runtime_status") == "authored"
        )
        if self.runtime is None:
            # Built-ins and authored success-pool overlays need no kernels pin.
            if builtin or authored:
                return None
            raise ValueError(f"Ruleset {self.ruleset!r} has no pinned runtime")
        runtime = self.runtime
        if builtin or authored or not isinstance(runtime, dict) or runtime.get("kind") != "declarative":
            raise ValueError(f"Invalid pinned runtime for {self.ruleset!r}")
        check = runtime.get("check")
        if check is not None and (not isinstance(check, dict) or check.get("kind") != "checks"
                                  or check.get("executor") != "rust"
                                  or check.get("spec", {}).get("ruleset") != self.ruleset
                                  or check.get("digest") != _spec_digest(check.get("spec"))):
            raise ValueError("Invalid pinned check program")
        pinned = pin_declarative_runtime(runtime.get("spec"), runtime.get("revision"),
                                         executor=runtime.get("executor"), check=check)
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
            "procedure_state": deepcopy(self.procedure_state),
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
# Backup / restore (file-level; desktop O-012 drill)
# --------------------------------------------------------------------------- #
class HostGraphMirror:
    """Host adapter over the Rust graph sidecar. Campaign objects stay on this side."""

    def __init__(self, native) -> None:
        self._native = native

    @property
    def ok(self) -> bool:
        return bool(getattr(self._native, "ok", False))

    @property
    def last_sync_mode(self) -> str:
        return str(getattr(self._native, "last_sync_mode", "noop"))

    @property
    def replace_count(self) -> int:
        return int(getattr(self._native, "replace_count", 0))

    @property
    def incremental_count(self) -> int:
        return int(getattr(self._native, "incremental_count", 0))

    def _payload(self, campaign) -> str:
        if hasattr(campaign, "to_dict"):
            campaign = campaign.to_dict()
        return json.dumps(campaign, sort_keys=True, default=str)

    def sync_campaign(self, campaign, *, force: bool = False) -> str:
        if not self.ok or campaign is None:
            return "noop"
        return str(self._native.sync_campaign(self._payload(campaign), bool(force)))

    def replace_campaign(self, campaign) -> None:
        if not self.ok or campaign is None:
            return
        self._native.replace_campaign(self._payload(campaign))

    def record_utterance(self, campaign_id: str, utterance: dict) -> None:
        if not self.ok:
            return
        self._native.record_utterance(
            campaign_id, json.dumps(utterance, sort_keys=True, default=str),
        )

    def evidence(self, campaign_id: str, knower: str) -> set[str]:
        if not self.ok:
            return set()
        return set(self._native.evidence(campaign_id, knower) or [])

    def npc_may_say(self, campaign_id: str, npc_id: str) -> list[str]:
        if not self.ok:
            return []
        return list(self._native.npc_may_say(campaign_id, npc_id) or [])

    def entity_ids_by_kind(self, campaign_id: str, kind: str) -> set[str]:
        if not self.ok:
            return set()
        return set(self._native.entity_ids_by_kind(campaign_id, kind) or [])

    def event_ids(self, campaign_id: str, type: str | None = None) -> set[str]:
        if not self.ok:
            return set()
        return set(self._native.event_ids(campaign_id, type) or [])

    def play_event_entity_ids(self, campaign_id: str) -> set[str]:
        if not self.ok:
            return set()
        return set(self._native.play_event_entity_ids(campaign_id) or [])

    def protocol_event_entity_ids(self, campaign_id: str, last_n: int = 10) -> list[str]:
        if not self.ok:
            return []
        return list(self._native.protocol_event_entity_ids(campaign_id, int(last_n)) or [])

    def utterance_ids(self, campaign_id: str) -> set[str]:
        if not self.ok:
            return set()
        return set(self._native.utterance_ids(campaign_id) or [])

    def utterance_texts(self, campaign_id: str) -> list[str]:
        if not self.ok:
            return []
        return list(self._native.utterance_texts(campaign_id) or [])

    def quorum_warrant_ids(self, campaign_id: str) -> set[str]:
        if not self.ok:
            return set()
        return set(self._native.quorum_warrant_ids(campaign_id) or [])

    def frame_warrant_ids(self, campaign_id: str) -> set[str]:
        if not self.ok:
            return set()
        return set(self._native.frame_warrant_ids(campaign_id) or [])

    def edge_pairs(self, campaign_id: str, relation: str) -> set[tuple[str, str]]:
        if not self.ok:
            return set()
        return {tuple(pair) for pair in (self._native.edge_pairs(campaign_id, relation) or [])}

    def backup_to(self, path: str) -> bool:
        if not self.ok:
            return False
        return bool(self._native.backup_to(path))

    def close(self) -> None:
        closer = getattr(self._native, "close", None)
        if callable(closer):
            closer()


class _NoopGraphMirror:
    ok = False
    last_sync_mode = "noop"
    replace_count = 0
    incremental_count = 0

    def sync_campaign(self, campaign, *, force: bool = False) -> str:
        return "noop"

    def replace_campaign(self, campaign) -> None:
        return None

    def close(self) -> None:
        return None

    def backup_to(self, path: str) -> bool:
        return False

    def evidence(self, campaign_id: str, knower: str) -> set[str]:
        return set()

    def npc_may_say(self, campaign_id: str, npc_id: str) -> list[str]:
        return []

    def entity_ids_by_kind(self, campaign_id: str, kind: str) -> set[str]:
        return set()

    def event_ids(self, campaign_id: str, type: str | None = None) -> set[str]:
        return set()

    def play_event_entity_ids(self, campaign_id: str) -> set[str]:
        return set()

    def protocol_event_entity_ids(self, campaign_id: str, last_n: int = 10) -> list[str]:
        return []

    def utterance_ids(self, campaign_id: str) -> set[str]:
        return set()

    def utterance_texts(self, campaign_id: str) -> list[str]:
        return []

    def quorum_warrant_ids(self, campaign_id: str) -> set[str]:
        return set()

    def frame_warrant_ids(self, campaign_id: str) -> set[str]:
        return set()

    def edge_pairs(self, campaign_id: str, relation: str) -> set[tuple[str, str]]:
        return set()

    def record_utterance(self, campaign_id: str, utterance: dict) -> None:
        return None


def open_graph_mirror(path: str | None = None) -> HostGraphMirror | _NoopGraphMirror:
    """Open the production graph sidecar. Rust owns the adapter when the core is present."""
    try:
        import enedi_core
    except ImportError:
        from .mnestic_store import open_mirror
        return open_mirror(path)
    native_cls = getattr(enedi_core, "NativeGraphMirror", None)
    if not callable(native_cls):
        raise RuntimeError("The native graph mirror is missing")
    return HostGraphMirror(native_cls(path or ":memory:"))


def mirror_sidecar_path(sqlite_path: str) -> "str | None":
    """Path of the Mnestic sidecar for a on-disk campaign DB, or None if N/A."""
    if not sqlite_path or sqlite_path == ":memory:":
        return None
    if sqlite_path.endswith(".mnestic.db"):
        return sqlite_path
    return sqlite_path + ".mnestic.db"


def _remove_sqlite_tree(path: str) -> None:
    """Remove a sqlite file and its WAL/SHM companions if present."""
    for suffix in ("", "-wal", "-shm"):
        candidate = path + suffix
        if os.path.exists(candidate):
            os.remove(candidate)


def _native_sqlite_probe(path: str) -> "dict | None":
    """Read a closed campaign file through Rust. None means the native module is absent."""
    try:
        import enedi_core
    except ImportError:
        return None
    probe = getattr(enedi_core, "store_probe_sqlite", None)
    if not callable(probe):
        return None
    try:
        body = json.loads(probe(path))
    except Exception as exc:
        raise RuntimeError(f"Backup integrity check failed: {exc}") from exc
    if not isinstance(body, dict):
        raise RuntimeError("Backup integrity check failed: native probe returned no report")
    return body


def _hold_crash_if_asked(boundary: str) -> None:
    """Hold an open write so a parent process can kill this one.

    Tests set ``ENEDI_CRASH_HOLD`` to a marker path. Production never sets it.
    """
    path = os.environ.get("ENEDI_CRASH_HOLD")
    if not path:
        return
    with open(path, "w", encoding="utf-8") as handle:
        handle.write(boundary)
    while True:
        time.sleep(3600)


def _assert_sqlite_integrity(path: str) -> None:
    """Refuse a backup or restore whose SQLite file fails ``PRAGMA integrity_check``."""
    probed = _native_sqlite_probe(path)
    if probed is not None:
        result = probed.get("integrity") or ""
        if result != "ok":
            raise RuntimeError(f"Backup integrity check failed: {result}")
        return
    if path and path != ":memory:":
        raise RuntimeError(
            "A file-backed backup needs the native store. "
            "Python SQLite cannot probe a live campaign file."
        )
    probe = sqlite3.connect(path)
    try:
        row = probe.execute("PRAGMA integrity_check").fetchone()
    finally:
        probe.close()
    result = row[0] if row is not None else ""
    if result != "ok":
        raise RuntimeError(f"Backup integrity check failed: {result}")


def _copy_sqlite_tree(src: str, dest: str) -> None:
    """Copy a sqlite main file plus any WAL/SHM sidecars."""
    shutil.copy2(src, dest)
    for suffix in ("-wal", "-shm"):
        side = src + suffix
        if os.path.exists(side):
            shutil.copy2(side, dest + suffix)


def backup_campaign_files(
    sqlite_path: str,
    dest_dir: str,
    *,
    connection: "sqlite3.Connection | None" = None,
    mirror=None,
) -> dict:
    """Copy a campaign sqlite DB (+ Mnestic sidecar if present) into ``dest_dir``.

    Prefer an open ``connection`` (sqlite backup API) and a live ``mirror``
    (Cozo ``backup``) so WAL contents are flushed. File-copy fallback includes
    ``-wal``/``-shm`` when the handles are already closed. Returns paths and
    the stamped schema version.
    """
    if not sqlite_path or sqlite_path == ":memory:":
        raise ValueError("Cannot file-backup an in-memory store")
    os.makedirs(dest_dir, exist_ok=True)
    dest_sqlite = os.path.join(dest_dir, _BACKUP_SQLITE_NAME)
    if connection is not None:
        if hasattr(connection, "backup_to"):
            schema_version = connection.backup_to(dest_sqlite)
        else:
            raise RuntimeError(
                "A live campaign backup needs the native store. "
                "Python SQLite cannot copy a live campaign file."
            )
        _assert_sqlite_integrity(dest_sqlite)
    else:
        if not os.path.exists(sqlite_path):
            raise FileNotFoundError(sqlite_path)
        _copy_sqlite_tree(sqlite_path, dest_sqlite)
        probed = _native_sqlite_probe(dest_sqlite)
        if probed is None:
            raise RuntimeError(
                "A file-backed backup needs the native store. "
                "Python SQLite cannot probe a live campaign file."
            )
        schema_version = int(probed.get("schema_version") or 0)
    _assert_sqlite_integrity(dest_sqlite)

    mnestic_dest = os.path.join(dest_dir, _BACKUP_SQLITE_NAME + ".mnestic.db")
    mnestic_out = None
    mirrored = False
    if mirror is not None and hasattr(mirror, "backup_to"):
        try:
            mirrored = bool(mirror.backup_to(mnestic_dest))
        except Exception:
            mirrored = False
    if mirrored:
        mnestic_out = mnestic_dest
    else:
        m_src = mirror_sidecar_path(sqlite_path)
        if m_src and os.path.exists(m_src):
            _copy_sqlite_tree(m_src, mnestic_dest)
            mnestic_out = mnestic_dest
        else:
            mnestic_dest = None
    if mnestic_out:
        _assert_sqlite_integrity(mnestic_out)

    meta = {
        "sqlite": dest_sqlite,
        "mnestic": mnestic_out,
        "schema_version": int(schema_version),
        "source": sqlite_path,
    }
    with open(os.path.join(dest_dir, _BACKUP_META_NAME), "w", encoding="utf-8") as fh:
        json.dump(meta, fh, indent=2, sort_keys=True)
    return meta


def restore_campaign_files(backup_dir: str, dest_sqlite: str) -> dict:
    """Restore a campaign DB (+ sidecar) from a ``backup_campaign_files`` directory.

    Overwrites ``dest_sqlite`` and its Mnestic sidecar path. Caller must not
    hold the destination open. Returns the restored paths.
    """
    src_sqlite = os.path.join(backup_dir, _BACKUP_SQLITE_NAME)
    if not os.path.exists(src_sqlite):
        raise FileNotFoundError(f"No {_BACKUP_SQLITE_NAME!r} in {backup_dir}")
    _assert_sqlite_integrity(src_sqlite)
    parent = os.path.dirname(os.path.abspath(dest_sqlite))
    if parent:
        os.makedirs(parent, exist_ok=True)
    # Drop live WAL/SHM so a stale journal cannot resurrect pre-restore rows.
    _remove_sqlite_tree(dest_sqlite)
    _copy_sqlite_tree(src_sqlite, dest_sqlite)
    _assert_sqlite_integrity(dest_sqlite)

    src_mirror = os.path.join(backup_dir, _BACKUP_SQLITE_NAME + ".mnestic.db")
    dest_mirror = mirror_sidecar_path(dest_sqlite)
    if dest_mirror:
        _remove_sqlite_tree(dest_mirror)
    mnestic_out = None
    if os.path.exists(src_mirror) and dest_mirror:
        _assert_sqlite_integrity(src_mirror)
        _copy_sqlite_tree(src_mirror, dest_mirror)
        _assert_sqlite_integrity(dest_mirror)
        mnestic_out = dest_mirror
    return {"sqlite": dest_sqlite, "mnestic": mnestic_out}


# --------------------------------------------------------------------------- #
# Persistent store
# --------------------------------------------------------------------------- #
class _RustRow(dict):
    """sqlite3.Row stand-in for callers that still read ``store.conn``."""

    def __init__(self, mapping: dict, values: list):
        super().__init__(mapping)
        self._values = list(values)

    def __getitem__(self, key):
        if isinstance(key, int):
            return self._values[key]
        return super().__getitem__(key)

    def keys(self):
        return super().keys()

    def __iter__(self):
        return iter(self._values)


class _RustCursor:
    def __init__(self, payload: dict):
        self._rows = [
            _RustRow(row.get("map") or {}, row.get("values") or [])
            for row in payload.get("rows") or []
        ]
        self.rowcount = int(payload.get("rowcount") or 0)
        self._index = 0

    def fetchone(self):
        if self._index >= len(self._rows):
            return None
        row = self._rows[self._index]
        self._index += 1
        return row

    def fetchall(self):
        rows = self._rows[self._index :]
        self._index = len(self._rows)
        return rows

    def __iter__(self):
        return iter(self.fetchall())


def _closed_programming_error(exc: BaseException) -> sqlite3.ProgrammingError | None:
    """Match sqlite3: a closed connection raises ProgrammingError, not a second write."""
    if "is closed" in str(exc):
        return sqlite3.ProgrammingError("Cannot operate on a closed database.")
    return None


class _RustConn:
    """Inspection and remaining SQL callers share the Rust-owned connection."""

    def __init__(self, native, *, archive: bool = False):
        self._native = native
        self._archive = archive
        self.row_factory = None
        self._trace = None

    def execute(self, sql, params=()):
        if self._trace is not None:
            self._trace(sql)
        text = str(sql).strip().rstrip(";").strip()
        head = text.split(None, 1)[0].upper() if text else ""
        if (
            ";" in text
            or head not in {"SELECT", "WITH", "EXPLAIN", "PRAGMA"}
            or (head == "PRAGMA" and "=" in str(sql))
        ):
            raise sqlite3.OperationalError("Python SQL cannot write a live campaign")
        try:
            payload = json.loads(
                self._native.execute(sql, json.dumps(list(params), default=str))
            )
        except Exception as exc:
            closed = _closed_programming_error(exc)
            if closed is not None:
                raise closed from exc
            raise
        return _RustCursor(payload)

    def executescript(self, sql):
        raise sqlite3.OperationalError("Python SQL cannot write a live campaign")

    def commit(self):
        if hasattr(self._native, "commit"):
            try:
                self._native.commit()
            except Exception as exc:
                closed = _closed_programming_error(exc)
                if closed is not None:
                    raise closed from exc
                if "no transaction is active" not in str(exc):
                    raise

    def rollback(self):
        if hasattr(self._native, "rollback"):
            try:
                self._native.rollback()
            except Exception as exc:
                closed = _closed_programming_error(exc)
                if closed is not None:
                    raise closed from exc
                if "no transaction is active" not in str(exc):
                    raise

    def close(self):
        closer = getattr(self._native, "close", None)
        if callable(closer):
            closer()

    def backup_to(self, dest_sqlite: str) -> int:
        try:
            return int(self._native.backup_to(dest_sqlite))
        except Exception as exc:
            closed = _closed_programming_error(exc)
            if closed is not None:
                raise closed from exc
            raise

    def backup(self, dest) -> None:
        row = dest.execute("PRAGMA database_list").fetchone()
        path = row[2] if not isinstance(row, sqlite3.Row) else row["file"]
        self.backup_to(path)

    def set_trace_callback(self, callback) -> None:
        self._trace = callback
        setter = getattr(self._native, "set_trace", None)
        if callable(setter):
            setter(callback)

    def setlimit(self, *_args, **_kwargs) -> None:
        return None

    def __enter__(self):
        self._native.begin_immediate()
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        if exc_type is None:
            self._native.commit()
        else:
            self._native.rollback()


def _native_store_available() -> bool:
    try:
        import enedi_core
    except ImportError:
        return False
    return callable(getattr(enedi_core, "NativeStore", None))


def _campaign_from_snapshot(snapshot: dict) -> Campaign:
    campaign = Campaign(
        id=snapshot["id"],
        scenario_id=snapshot["scenario_id"],
        ruleset=snapshot["ruleset"],
        status=snapshot.get("status") or "active",
        created_at=snapshot.get("created_at") or now(),
        updated_at=snapshot.get("updated_at") or now(),
        current_location=snapshot.get("current_location"),
        objectives=snapshot.get("objectives") or {},
        procedure_state=snapshot.get("procedure_state") or {},
        runtime=snapshot.get("runtime"),
        play_source=str(snapshot.get("play_source") or "unknown"),
        scenario_revision=snapshot.get("scenario_revision"),
        seed=snapshot.get("seed"),
        deterministic=bool(snapshot.get("deterministic", True)),
        roller_state=snapshot.get("roller_state"),
    )
    for entity_id, entity in (snapshot.get("entities") or {}).items():
        campaign.entities[entity_id] = Entity(
            id=entity.get("id") or entity_id,
            kind=entity.get("kind") or "",
            name=entity.get("name") or "",
            data=entity.get("data") or {},
        )
    for edge in snapshot.get("edges") or []:
        campaign.edges.append(
            Edge(edge["src"], edge["dst"], edge["relation"], edge.get("data") or {})
        )
    for fact in snapshot.get("facts") or []:
        campaign.facts.append(
            Fact(fact["id"], fact["kind"], fact["text"], fact.get("known_by") or [])
        )
    for roll in snapshot.get("roll_log") or []:
        campaign.roll_log.append(
            RollRecord(
                id=roll["id"],
                campaign_id=roll.get("campaign_id") or campaign.id,
                ts=roll.get("ts") or "",
                actor=roll.get("actor") or "",
                formula=roll.get("formula") or "",
                total=int(roll.get("total") or 0),
                dice=roll.get("dice") or [],
                modifier=int(roll.get("modifier") or 0),
                purpose=roll.get("purpose") or "",
                outcome=roll.get("outcome"),
            )
        )
    for event in snapshot.get("event_log") or []:
        campaign.event_log.append(
            EventRecord(
                id=event["id"],
                campaign_id=event.get("campaign_id") or campaign.id,
                ts=event.get("ts") or "",
                type=event.get("type") or "",
                payload=event.get("payload") or {},
            )
        )
    campaign.utterances = list(snapshot.get("utterances") or [])
    return campaign


def _serialized(method):
    """Keep standalone host calls from observing another turn's nesting depth."""
    @wraps(method)
    def locked(self, *args, **kwargs):
        with self._writer:
            return method(self, *args, **kwargs)
    return locked


class StateStore:
    """A SQLite-backed persistent store. The source of truth for a campaign.

    Open the same path twice to *resume*; the campaign is fully reconstructable
    from its rows. ``save`` is idempotent (INSERT OR IGNORE on append-only logs,
    full rewrite of mutable rows), so closing and reopening recovers exactly.

    ``PRAGMA user_version`` is checked on open (see ``SCHEMA_VERSION``). Use
    ``backup`` / ``restore_from_backup`` for file-level campaign recovery drills.
    Query-only callers can pass ``enable_mirror=False`` to skip opening Mnestic.
    """

    def __init__(self, path: str = ":memory:", *, mirror=None,
                 mirror_path: "str | None" = None, enable_mirror: bool = True) -> None:
        self.path = path
        self._native = None
        self._writer = RLock()
        self._tx_depth = 0
        self._pending_mirrors = []
        if _native_store_available():
            import enedi_core
            try:
                self._native = enedi_core.NativeStore(path)
            except Exception as exc:
                message = str(exc)
                if "newer than supported" in message:
                    raise RuntimeError(message) from exc
                raise
            self.conn = _RustConn(self._native)
        else:
            # A live campaign file stays on Rust. Python SQLite is only the
            # in-memory test store when the native module is absent.
            if path and path != ":memory:":
                raise RuntimeError(
                    "A file-backed campaign needs the native store. "
                    "Python SQLite cannot write a live campaign file."
                )
            # The phone server handles one request at a time (single-threaded), so writes
            # are serialised. The flag lets a test harness drive the server from another
            # thread without tripping sqlite3's creator-thread check.
            self.conn = sqlite3.connect(path, check_same_thread=False)
            self.conn.row_factory = sqlite3.Row
            try:
                self.conn.execute("PRAGMA foreign_keys=ON")
                self._create()
                self._migrate()
            except Exception:
                self.conn.close()
                raise
        # Dual-write: the graph mirror records evidence and knowledge.
        # SQLite remains the engine source of truth. A missing adapter is a no-op.
        if not enable_mirror:
            self.mirror = None
        elif mirror is not None:
            self.mirror = mirror
        else:
            if mirror_path is not None:
                mpath = mirror_path
            elif path and path != ":memory:":
                mpath = mirror_sidecar_path(path) or ":memory:"
            else:
                mpath = ":memory:"
            self.mirror = open_graph_mirror(mpath)

    def schema_version(self) -> int:
        """SQLite ``user_version`` stamped by ``_migrate`` on open."""
        if self._native is not None:
            return int(self._native.schema_version())
        return int(self.conn.execute("PRAGMA user_version").fetchone()[0])

    def _migrate(self) -> None:
        """Stamp / refuse based on ``SCHEMA_VERSION``; apply structural steps when bumping."""
        ver = self.schema_version()
        if ver > SCHEMA_VERSION:
            raise RuntimeError(
                f"Campaign DB schema version {ver} is newer than supported "
                f"{SCHEMA_VERSION} ({self.path})"
            )
        if ver < SCHEMA_VERSION:
            if ver < 2:
                self._migrate_to_v2()
            if ver < 3:
                self._migrate_to_v3()
            if ver < 4:
                self._migrate_to_v4()
            self.conn.execute(f"PRAGMA user_version={SCHEMA_VERSION}")
            self.conn.commit()
        self._migrate_procedure_tables()
        self._ensure_action_state()

    def _migrate_procedure_tables(self) -> None:
        """Procedure runtime records on the campaign connection. Schema 4 adds session_host."""
        self.conn.executescript(
            """
            CREATE TABLE IF NOT EXISTS procedure_plans (
                digest TEXT PRIMARY KEY,
                compiler INTEGER NOT NULL,
                catalogue TEXT NOT NULL,
                document TEXT NOT NULL,
                source TEXT NOT NULL,
                operations TEXT NOT NULL,
                scenario_digest TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS procedure_sessions (
                campaign_id TEXT PRIMARY KEY,
                digest TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                phase TEXT NOT NULL,
                session TEXT NOT NULL,
                random_state TEXT NOT NULL,
                budgets TEXT NOT NULL,
                executor TEXT NOT NULL DEFAULT 'python',
                claims TEXT NOT NULL DEFAULT '{}',
                effects TEXT NOT NULL DEFAULT '[]',
                epochs TEXT NOT NULL DEFAULT '{}'
            );
            CREATE TABLE IF NOT EXISTS procedure_commands (
                campaign_id TEXT NOT NULL,
                command_id TEXT NOT NULL,
                seat TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL,
                request_digest TEXT NOT NULL,
                base_version INTEGER NOT NULL DEFAULT 0,
                outcome_version INTEGER NOT NULL DEFAULT 0,
                input TEXT NOT NULL DEFAULT '{}',
                result TEXT NOT NULL,
                receipt TEXT NOT NULL,
                PRIMARY KEY (campaign_id, command_id)
            );
            CREATE TABLE IF NOT EXISTS procedure_events (
                campaign_id TEXT NOT NULL,
                seq INTEGER NOT NULL,
                ordinal INTEGER NOT NULL,
                visibility TEXT NOT NULL,
                event_type TEXT NOT NULL DEFAULT '',
                lineage TEXT NOT NULL DEFAULT '',
                causation TEXT NOT NULL DEFAULT '',
                source_path TEXT NOT NULL DEFAULT '',
                before_delta TEXT NOT NULL DEFAULT '',
                after_delta TEXT NOT NULL DEFAULT '',
                tape TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL,
                PRIMARY KEY (campaign_id, seq, ordinal)
            );
            CREATE INDEX IF NOT EXISTS procedure_events_campaign
                ON procedure_events(campaign_id, seq);
            CREATE TABLE IF NOT EXISTS procedure_outbox (
                event_id TEXT NOT NULL,
                sink TEXT NOT NULL,
                state TEXT NOT NULL,
                sequence INTEGER NOT NULL DEFAULT 0,
                retry INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (event_id, sink)
            );
            """
        )
        from .runtime import _ensure_executor
        _ensure_executor(self.conn)
        cols = {row["name"] for row in self.conn.execute("PRAGMA table_info(campaigns)")}
        if "roller_state" not in cols:
            self.conn.execute("ALTER TABLE campaigns ADD COLUMN roller_state TEXT")
        self.conn.commit()

    def _ensure_action_state(self) -> None:
        """Each logged action can carry the state and the receipt that followed it."""
        cols = {row["name"] for row in self.conn.execute("PRAGMA table_info(action_log)")}
        changed = False
        if cols and "state" not in cols:
            self.conn.execute("ALTER TABLE action_log ADD COLUMN state TEXT")
            changed = True
        if cols and "receipt" not in cols:
            self.conn.execute("ALTER TABLE action_log ADD COLUMN receipt TEXT")
            changed = True
        if changed:
            self.conn.commit()

    @contextmanager
    def transaction(self):
        """Several writes commit together. A nested call joins the open transaction.

        The outer scope takes the write lock immediately so a second connection
        cannot start another writer for this store while the transaction is open.
        """
        with self._writer, self._transaction():
            yield

    @contextmanager
    def _transaction(self):
        outer = self._tx_depth == 0
        if outer:
            if self._native is not None:
                self._native.begin_immediate()
            else:
                self.conn.execute("BEGIN IMMEDIATE")
        self._tx_depth += 1
        try:
            yield
            if outer:
                if self._native is not None:
                    self._native.commit()
                else:
                    self.conn.commit()
                mirrors = self._pending_mirrors
                self._pending_mirrors = []
                for campaign in mirrors:
                    self._mirror(campaign)
        except Exception:
            if outer:
                try:
                    if self._native is not None:
                        self._native.rollback()
                    else:
                        self.conn.rollback()
                except sqlite3.Error:
                    pass
                self._pending_mirrors = []
            raise
        finally:
            self._tx_depth -= 1

    def _migrate_to_v2(self) -> None:
        """Playtest Stats: campaign provenance, scenario_versions, action_log."""
        cols = {row["name"] for row in self.conn.execute("PRAGMA table_info(campaigns)")}
        if "play_source" not in cols:
            self.conn.execute(
                "ALTER TABLE campaigns ADD COLUMN play_source TEXT NOT NULL DEFAULT 'unknown'"
            )
        if "scenario_revision" not in cols:
            self.conn.execute("ALTER TABLE campaigns ADD COLUMN scenario_revision TEXT")
        if "seed" not in cols:
            self.conn.execute("ALTER TABLE campaigns ADD COLUMN seed INTEGER")
        if "deterministic" not in cols:
            self.conn.execute(
                "ALTER TABLE campaigns ADD COLUMN deterministic INTEGER NOT NULL DEFAULT 1"
            )
        self.conn.executescript(
            """
            CREATE TABLE IF NOT EXISTS scenario_versions (
                revision    TEXT PRIMARY KEY,
                scenario_id TEXT NOT NULL,
                captured_at TEXT NOT NULL,
                source      TEXT NOT NULL DEFAULT 'play',
                document    TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS action_log (
                campaign_id TEXT NOT NULL,
                seq         INTEGER NOT NULL,
                ts          TEXT NOT NULL,
                spec        TEXT NOT NULL,
                ok          INTEGER NOT NULL DEFAULT 1,
                error       TEXT,
                chooser     TEXT,
                state       TEXT,
                receipt     TEXT,
                PRIMARY KEY (campaign_id, seq)
            );
            """
        )

    def _migrate_to_v3(self) -> None:
        """Pay index build/write-maintenance costs for indexed Stats reads."""
        self.conn.executescript(
            """
            CREATE INDEX IF NOT EXISTS campaigns_stats
                ON campaigns(scenario_id, updated_at DESC);
            CREATE INDEX IF NOT EXISTS scenario_versions_stats
                ON scenario_versions(scenario_id, captured_at DESC);
            CREATE INDEX IF NOT EXISTS event_log_stats ON event_log(campaign_id, type);
            CREATE INDEX IF NOT EXISTS roll_log_stats ON roll_log(campaign_id, outcome);
            """
        )

    def _migrate_to_v4(self) -> None:
        """Session presence lives beside the campaign."""
        self.conn.execute(
            """
            CREATE TABLE IF NOT EXISTS session_host (
                campaign_id TEXT PRIMARY KEY,
                state TEXT NOT NULL
            )
            """
        )

    def backup(self, dest_dir: str) -> dict:
        """Snapshot this store's sqlite file (+ Mnestic sidecar) into ``dest_dir``."""
        return backup_campaign_files(
            self.path, dest_dir, connection=self.conn, mirror=getattr(self, "mirror", None),
        )

    @classmethod
    def restore_from_backup(cls, backup_dir: str, dest_path: str, **kwargs) -> "StateStore":
        """Restore files from ``backup_dir`` onto ``dest_path`` and open a store."""
        restore_campaign_files(backup_dir, dest_path)
        return cls(dest_path, **kwargs)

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
            CREATE TABLE IF NOT EXISTS scenario_versions (
                revision    TEXT PRIMARY KEY,
                scenario_id TEXT NOT NULL,
                captured_at TEXT NOT NULL,
                source      TEXT NOT NULL DEFAULT 'play',
                document    TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS action_log (
                campaign_id TEXT NOT NULL,
                seq         INTEGER NOT NULL,
                ts          TEXT NOT NULL,
                spec        TEXT NOT NULL,
                ok          INTEGER NOT NULL DEFAULT 1,
                error       TEXT,
                chooser     TEXT,
                state       TEXT,
                receipt     TEXT,
                PRIMARY KEY (campaign_id, seq)
            );
            """
        )
        cols = {row["name"] for row in c.execute("PRAGMA table_info(campaigns)")}
        if "procedure_state" not in cols:
            c.execute("ALTER TABLE campaigns ADD COLUMN procedure_state TEXT")
        if "runtime" not in cols:
            c.execute("ALTER TABLE campaigns ADD COLUMN runtime TEXT")
        if "play_source" not in cols:
            c.execute(
                "ALTER TABLE campaigns ADD COLUMN play_source TEXT NOT NULL DEFAULT 'unknown'"
            )
        if "scenario_revision" not in cols:
            c.execute("ALTER TABLE campaigns ADD COLUMN scenario_revision TEXT")
        if "seed" not in cols:
            c.execute("ALTER TABLE campaigns ADD COLUMN seed INTEGER")
        if "deterministic" not in cols:
            c.execute(
                "ALTER TABLE campaigns ADD COLUMN deterministic INTEGER NOT NULL DEFAULT 1"
            )
        if "roller_state" not in cols:
            c.execute("ALTER TABLE campaigns ADD COLUMN roller_state TEXT")
        c.commit()

    # -- campaign metadata --
    def campaign_head(self, slot: str, scenario_id: str) -> str | None:
        if self._native is not None:
            return self._native.campaign_head(slot, scenario_id)
        row = self.conn.execute(
            "SELECT campaign_id FROM campaign_heads WHERE slot=? AND scenario_id=?",
            (slot, scenario_id),
        ).fetchone()
        return row["campaign_id"] if row else None

    def set_campaign_head(self, slot: str, scenario_id: str, campaign_id: str) -> None:
        if self._native is not None:
            self._native.set_campaign_head(slot, scenario_id, campaign_id)
            return
        with self.conn:
            self._write_campaign_head(slot, scenario_id, campaign_id)

    def _write_campaign_head(self, slot: str, scenario_id: str, campaign_id: str) -> None:
        self.conn.execute(
            """INSERT INTO campaign_heads (slot, scenario_id, campaign_id) VALUES (?, ?, ?)
               ON CONFLICT(slot, scenario_id) DO UPDATE SET campaign_id=excluded.campaign_id""",
            (slot, scenario_id, campaign_id),
        )

    def read_transcript(self, campaign_id: str) -> str | None:
        if self._native is not None:
            return self._native.read_transcript(campaign_id)
        row = self.conn.execute(
            "SELECT contents FROM table_transcripts WHERE campaign_id=?", (campaign_id,),
        ).fetchone()
        return row["contents"] if row else None

    def _write_transcript(self, campaign_id: str, contents: str) -> None:
        if self._native is not None:
            self._native.save_transcript(campaign_id, contents)
            return
        self.conn.execute(
            """INSERT INTO table_transcripts (campaign_id, contents) VALUES (?, ?)
               ON CONFLICT(campaign_id) DO UPDATE SET contents=excluded.contents""",
            (campaign_id, contents),
        )

    @_serialized
    def save_transcript(self, campaign_id: str, contents: str) -> None:
        if self._native is not None:
            if self._tx_depth:
                self._write_transcript(campaign_id, contents)
                return
            self._native.begin_immediate()
            try:
                self._write_transcript(campaign_id, contents)
                self._native.commit()
            except Exception:
                self._native.rollback()
                raise
            return
        with self.conn:
            self._write_transcript(campaign_id, contents)

    @_serialized
    def create_campaign(
        self, c: Campaign, *, transcript: str | None = None, head_slot: str | None = None,
    ) -> str:
        if self._native is not None:
            payload = c.to_dict()
            if head_slot is not None:
                payload["head_slot"] = head_slot

            def write_native() -> str:
                updated = self._native.save_snapshot(
                    json.dumps(payload, sort_keys=True, default=str)
                )
                self._upsert_entities(c)
                if getattr(self, "crash_after", None) == "campaign":
                    _hold_crash_if_asked("campaign")
                    raise OSError("crash after campaign write")
                if transcript is not None:
                    self._write_transcript(c.id, transcript)
                return updated

            try:
                if self._tx_depth:
                    updated_at = write_native()
                    self._pending_mirrors.append(c)
                else:
                    self._native.begin_immediate()
                    try:
                        updated_at = write_native()
                        self._native.commit()
                    except Exception:
                        self._native.rollback()
                        raise
                    self._mirror(c)
            except Exception as exc:
                message = str(exc)
                if "test write failure" in message or "constraint" in message.lower() or "abort" in message.lower():
                    raise sqlite3.IntegrityError(message) from exc
                if isinstance(exc, (ValueError, OSError, sqlite3.IntegrityError)):
                    raise
                raise ValueError(message) from exc
            c.updated_at = updated_at
            return c.id
        updated_at = now()

        def write() -> None:
            runtime = json.dumps(c.runtime, sort_keys=True) if c.runtime is not None else None
            play_source = str(getattr(c, "play_source", None) or "unknown")
            scenario_revision = getattr(c, "scenario_revision", None)
            seed = getattr(c, "seed", None)
            deterministic = 1 if getattr(c, "deterministic", True) else 0
            write = self.conn.execute(
                """INSERT INTO campaigns
                   (id, scenario_id, ruleset, status, created_at, updated_at, current_location,
                    objectives, runtime, play_source, scenario_revision, seed, deterministic)
                   VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)
                   ON CONFLICT(id) DO UPDATE SET
                     status=excluded.status, updated_at=excluded.updated_at,
                     current_location=excluded.current_location, objectives=excluded.objectives,
                     play_source=COALESCE(excluded.play_source, campaigns.play_source),
                     scenario_revision=COALESCE(excluded.scenario_revision, campaigns.scenario_revision),
                     seed=COALESCE(excluded.seed, campaigns.seed),
                     deterministic=excluded.deterministic
                   WHERE campaigns.ruleset = excluded.ruleset
                     AND campaigns.runtime IS excluded.runtime""",
                (c.id, c.scenario_id, c.ruleset, c.status, c.created_at, updated_at,
                 c.current_location, json.dumps(c.objectives), runtime,
                 play_source, scenario_revision, seed, deterministic),
            )
            if not write.rowcount:
                raise ValueError("An existing campaign's ruleset and pinned runtime cannot change")
            self.conn.execute("UPDATE campaigns SET procedure_state = ? WHERE id = ?",
                              (json.dumps(c.procedure_state or {}), c.id))
            if c.roller_state is not None:
                self.conn.execute("UPDATE campaigns SET roller_state = ? WHERE id = ?",
                                  (json.dumps(c.roller_state), c.id))
            self._upsert_entities(c)
            if getattr(self, "crash_after", None) == "campaign":
                _hold_crash_if_asked("campaign")
                raise OSError("crash after campaign write")
            if transcript is not None:
                self._write_transcript(c.id, transcript)
            if head_slot is not None:
                self._write_campaign_head(head_slot, c.scenario_id, c.id)

        if self._tx_depth:
            write()
            self._pending_mirrors.append(c)
        else:
            with self.conn:
                write()
            self._mirror(c)
        c.updated_at = updated_at
        return c.id

    def _mirror(self, c: Campaign) -> None:
        mirror = getattr(self, "mirror", None)
        if mirror is None:
            return
        try:
            # Prefer incremental put/delete; replace on first sync / force / failure.
            sync = getattr(mirror, "sync_campaign", None)
            if callable(sync):
                sync(c)
            else:
                mirror.replace_campaign(c)
        except Exception:
            # Mirror must never break engine saves.
            pass

    def _upsert_entities(self, c: Campaign) -> None:
        if self._native is not None:
            self._native.save_snapshot(json.dumps(c.to_dict(), sort_keys=True, default=str))
            return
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
        """Persist one campaign in a single transaction.

        A failure rolls the write back, so the stored campaign and every other
        campaign in this file stay as they were. History already committed
        remains. This is 'save' in save/resume.
        """
        self.create_campaign(c)

    def load_campaign_metadata(self, campaign_id: str) -> Campaign:
        """Read campaign metadata without hydrating graph, rolls, or events."""
        if self._native is not None:
            try:
                snapshot = json.loads(self._native.load_metadata(campaign_id))
            except Exception as exc:
                raise KeyError(str(exc)) from exc
            return _campaign_from_snapshot(snapshot)
        row = self.conn.execute("SELECT * FROM campaigns WHERE id=?", (campaign_id,)).fetchone()
        if not row:
            raise KeyError(f"No campaign {campaign_id!r} in {self.path}")
        keys = row.keys()
        return Campaign(
            id=row["id"],
            scenario_id=row["scenario_id"],
            ruleset=row["ruleset"],
            status=row["status"],
            created_at=row["created_at"],
            updated_at=row["updated_at"],
            current_location=row["current_location"],
            objectives=json.loads(row["objectives"] or "{}"),
            procedure_state=json.loads(row["procedure_state"] or "{}"),
            runtime=json.loads(row["runtime"]) if row["runtime"] is not None else None,
            play_source=str(row["play_source"] if "play_source" in keys and row["play_source"] else "unknown"),
            scenario_revision=row["scenario_revision"] if "scenario_revision" in keys else None,
            seed=row["seed"] if "seed" in keys else None,
            deterministic=bool(row["deterministic"]) if "deterministic" in keys and row["deterministic"] is not None else True,
            roller_state=json.loads(row["roller_state"]) if "roller_state" in keys and row["roller_state"] else None,
        )

    @_serialized
    def load_campaign(self, campaign_id: str) -> Campaign:
        """Reconstruct a campaign from its rows. This is 'resume'."""
        if self._native is not None:
            try:
                snapshot = json.loads(self._native.load_snapshot(campaign_id))
            except Exception as exc:
                raise KeyError(str(exc)) from exc
            return _campaign_from_snapshot(snapshot)
        c = self.load_campaign_metadata(campaign_id)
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

    @staticmethod
    def content_revision(document: dict) -> str:
        """Path-independent digest of a scenario document for scenario_versions."""
        from . import core_bridge

        if core_bridge.rust_available():
            return core_bridge.store_content_revision(document)
        canonical = json.dumps(document, sort_keys=True, default=str, separators=(",", ":"))
        return hashlib.sha256(canonical.encode("utf-8")).hexdigest()

    def upsert_scenario_version(
        self, scenario_id: str, document: dict, *, source: str = "play",
        revision: str | None = None,
    ) -> str:
        if self._native is not None:
            return self._native.upsert_scenario_version(
                scenario_id,
                json.dumps(document, sort_keys=True, default=str),
                source,
                revision,
            )
        rev = revision or self.content_revision(document)
        payload = json.dumps(document, sort_keys=True, default=str)
        with self.conn:
            self.conn.execute(
                """INSERT INTO scenario_versions (revision, scenario_id, captured_at, source, document)
                   VALUES (?,?,?,?,?)
                   ON CONFLICT(revision) DO UPDATE SET
                     scenario_id=excluded.scenario_id,
                     source=CASE WHEN scenario_versions.source='save' THEN 'save' ELSE excluded.source END""",
                (rev, scenario_id, now(), source, payload),
            )
        return rev

    def load_scenario_version(self, revision: str) -> dict | None:
        if self._native is not None:
            loaded = json.loads(self._native.load_scenario_version(revision))
            return loaded
        row = self.conn.execute(
            "SELECT revision, scenario_id, captured_at, source, document FROM scenario_versions WHERE revision=?",
            (revision,),
        ).fetchone()
        if not row:
            return None
        return {
            "revision": row["revision"],
            "scenario_id": row["scenario_id"],
            "captured_at": row["captured_at"],
            "source": row["source"],
            "document": json.loads(row["document"]),
        }

    def list_scenario_versions(self, scenario_id: str) -> list[dict]:
        if self._native is not None:
            return json.loads(self._native.list_scenario_versions(scenario_id))
        rows = self.conn.execute(
            """SELECT revision, scenario_id, captured_at, source
               FROM scenario_versions WHERE scenario_id=? ORDER BY captured_at DESC""",
            (scenario_id,),
        ).fetchall()
        return [dict(r) for r in rows]

    @_serialized
    def seated_command(self, campaign_id: str, command_id: str) -> dict | None:
        """The stored result of a seated command, if this id was already applied."""
        if self._native is not None:
            return json.loads(self._native.seated_command(campaign_id, command_id))
        row = self.conn.execute(
            """SELECT request_digest, result FROM procedure_commands
               WHERE campaign_id = ? AND command_id = ?""",
            (campaign_id, command_id),
        ).fetchone()
        if row is None:
            return None
        return {"digest": row["request_digest"], "result": json.loads(row["result"])}

    @_serialized
    def remember_seated_command(
        self, campaign_id: str, command_id: str, kind: str, digest: str, result: dict,
    ) -> None:
        """Persist a seated command. A second insert of the same id conflicts."""
        if self._native is not None:
            try:
                self._native.remember_seated_command(
                    campaign_id, command_id, kind, digest,
                    json.dumps(result, sort_keys=True, default=str),
                )
            except Exception as exc:
                raise sqlite3.IntegrityError(str(exc)) from exc
            return
        payload = (
            campaign_id, command_id, str(kind or ""), digest,
            json.dumps(result, sort_keys=True, default=str), command_id,
        )

        def write() -> None:
            self.conn.execute(
                """INSERT INTO procedure_commands
                   (campaign_id, command_id, kind, request_digest, result, receipt)
                   VALUES (?, ?, ?, ?, ?, ?)""",
                payload,
            )

        if self._tx_depth:
            write()
            return
        with self.conn:
            write()

    def commit_outcome(
        self,
        campaign: Campaign,
        spec: dict,
        *,
        ok: bool = True,
        error: str | None = None,
        chooser: str | None = None,
        state: dict | None = None,
        receipt: dict | None = None,
        command_id: str | None = None,
        kind: str = "",
        digest: str | None = None,
        result: dict | None = None,
        crash_after: str | None = None,
    ) -> int:
        """Persist the campaign with the receipt, replay entry, and command identity.

        The writes commit once together. A crash after the campaign write, after
        the receipt, or after the identity row leaves the previous campaign.
        A receipt that already carries an ``id`` cannot be stored twice for the
        same campaign.
        """
        with self.transaction():
            self.save(campaign)
            if crash_after == "campaign":
                _hold_crash_if_asked("campaign")
                raise OSError("crash after campaign write")
            return self.commit_play_step(
                campaign.id, spec, ok=ok, error=error, chooser=chooser,
                state=state, receipt=receipt, command_id=command_id, kind=kind,
                digest=digest, result=result, crash_after=crash_after,
            )

    def commit_play_step(
        self,
        campaign_id: str,
        spec: dict,
        *,
        ok: bool = True,
        error: str | None = None,
        chooser: str | None = None,
        state: dict | None = None,
        receipt: dict | None = None,
        command_id: str | None = None,
        kind: str = "",
        digest: str | None = None,
        result: dict | None = None,
        crash_after: str | None = None,
    ) -> int:
        """Write the receipt, replay entry, and command identity in one transaction.

        The campaign snapshot is already in the open play transaction. A crash
        between the receipt and the identity row rolls both back with that
        snapshot.
        """
        with self.transaction():
            hook = crash_after if crash_after is not None else getattr(self, "crash_after", None)
            if self._native is not None:
                try:
                    seq = int(
                        self._native.commit_receipt(
                            campaign_id,
                            json.dumps(spec, sort_keys=True, default=str),
                            ok,
                            error,
                            chooser,
                            None if state is None else json.dumps(state, sort_keys=True, default=str),
                            None if receipt is None else json.dumps(
                                receipt, sort_keys=True, default=str,
                            ),
                            command_id,
                            kind,
                            digest,
                            None if result is None else json.dumps(
                                result, sort_keys=True, default=str,
                            ),
                            hook,
                        )
                    )
                except Exception as exc:
                    message = str(exc)
                    if "duplicate receipt" in message:
                        raise sqlite3.IntegrityError("duplicate receipt") from exc
                    if "UNIQUE" in message or "constraint" in message.lower():
                        raise sqlite3.IntegrityError(message) from exc
                    if "crash after" in message:
                        _hold_crash_if_asked(hook or "receipt")
                        raise OSError(message) from exc
                    raise
                self._remember_procedure_archive(campaign_id)
                return seq
            seq = self.append_action(
                campaign_id, spec, ok=ok, error=error, chooser=chooser,
                state=state, receipt=receipt,
            )
            if hook == "receipt":
                _hold_crash_if_asked("receipt")
                raise OSError("crash after receipt write")
            if command_id and digest and result is not None:
                self.remember_seated_command(campaign_id, command_id, kind, digest, result)
            if hook == "identity":
                _hold_crash_if_asked("identity")
                raise OSError("crash after identity write")
            self._remember_procedure_archive(campaign_id)
            return seq

    def _remember_procedure_archive(self, campaign_id: str) -> None:
        """Keep the Archive session digest with the seated procedure campaign."""
        campaign = self.load_campaign(campaign_id)
        runtime = campaign.runtime if isinstance(campaign.runtime, dict) else {}
        digest = runtime.get("digest")
        if runtime.get("kind") != "procedures" or not isinstance(digest, str) or not digest:
            return
        from .runtime import Archive

        archive = Archive.on(self.conn)
        current = archive.session(campaign_id)
        if current is not None and current.get("digest") not in (None, digest):
            return
        state = campaign.procedure_state if isinstance(campaign.procedure_state, dict) else {}
        pending = state.get("pending")
        archive.put_session(campaign_id, {
            "digest": digest,
            "sequence": self.last_action_seq(campaign_id) or 1,
            "phase": "waiting" if pending else "running",
            "session": state,
            "random_state": campaign.roller_state or {},
            "budgets": {},
            "executor": state.get("executor") or "rust",
        })

    def rewrite_action_state(self, campaign_id: str, seq: int, state: dict) -> None:
        """Replace one logged fingerprint. Replay uses this only as a native write."""
        if self._native is None:
            self.conn.execute(
                "UPDATE action_log SET state=? WHERE campaign_id=? AND seq=?",
                (json.dumps(state, sort_keys=True), campaign_id, seq),
            )
            return
        self._native.rewrite_action_state(
            campaign_id, int(seq), json.dumps(state, sort_keys=True, default=str),
        )

    def finish_waiting_step(
        self, campaign_id: str, seq: int, spec: dict, *,
        state: dict | None = None, receipt: dict | None = None,
        command_id: str | None = None, kind: str = "",
        digest: str | None = None, result: dict | None = None,
        crash_after: str | None = None,
    ) -> None:
        """Turn a stored waiting_roll step into the finished command."""
        hook = crash_after if crash_after is not None else getattr(self, "crash_after", None)
        if self._native is not None:
            finish = getattr(self._native, "finish_waiting_step", None)
            if not callable(finish):
                raise RuntimeError("EXECUTOR_UNAVAILABLE: rebuild the core to finish a paused roll")
            try:
                finish(
                    campaign_id, int(seq), json.dumps(spec, sort_keys=True, default=str),
                    None if state is None else json.dumps(state, sort_keys=True, default=str),
                    None if receipt is None else json.dumps(receipt, sort_keys=True, default=str),
                    command_id, kind, digest,
                    None if result is None else json.dumps(result, sort_keys=True, default=str),
                    hook,
                )
            except Exception as exc:
                if "crash after" in str(exc):
                    _hold_crash_if_asked(hook or "waiting")
                    raise OSError(str(exc)) from exc
                raise
            return
        self.conn.execute(
            """UPDATE action_log SET spec=?, state=?, receipt=?, ok=1, error=NULL
               WHERE campaign_id=? AND seq=?""",
            (
                json.dumps(spec, sort_keys=True),
                None if state is None else json.dumps(state, sort_keys=True),
                None if receipt is None else json.dumps(receipt, sort_keys=True),
                campaign_id, seq,
            ),
        )
        if command_id and digest and result is not None:
            self.remember_seated_command(campaign_id, command_id, kind, digest, result)

    def install_abort_trigger(self, table: str, message: str = "test write failure") -> None:
        """Abort the next insert on ``table``. Used to prove a failed write rolls back."""
        if self._native is None:
            self.conn.execute(
                f"""CREATE TRIGGER reject_{table} BEFORE INSERT ON {table}
                    BEGIN SELECT RAISE(ABORT, '{message}'); END"""
            )
            return
        self._native.install_abort_trigger(table, message)

    def import_campaign(self, document: dict) -> Campaign:
        """Write an imported campaign document through the live store."""
        if self._native is not None:
            self._native.import_campaign(json.dumps(document, sort_keys=True, default=str))
            return self.load_campaign(document["id"])
        campaign = _campaign_from_snapshot(document)
        self.save(campaign)
        return self.load_campaign(campaign.id)

    @_serialized
    def append_action(
        self, campaign_id: str, spec: dict, *, ok: bool = True,
        error: str | None = None, chooser: str | None = None,
        state: dict | None = None, receipt: dict | None = None,
    ) -> int:
        """Append one replay entry and, when given, the receipt of that step.

        A caller that already holds a transaction commits this row with the
        campaign it describes. A failure there rolls the entry and the campaign
        back together. A receipt ``id`` that is already on this campaign's log
        is refused so a retry cannot store the same outcome twice.
        """
        payload = None if state is None else json.dumps(state, sort_keys=True, default=str)
        receipt_payload = None if receipt is None else json.dumps(
            receipt, sort_keys=True, default=str,
        )
        if self._native is not None:
            try:
                return int(
                    self._native.append_action(
                        campaign_id,
                        json.dumps(spec, sort_keys=True, default=str),
                        ok,
                        error,
                        chooser,
                        None if payload is None else payload,
                        None if receipt_payload is None else receipt_payload,
                    )
                )
            except Exception as exc:
                message = str(exc)
                if "duplicate receipt" in message:
                    raise sqlite3.IntegrityError("duplicate receipt") from exc
                raise
        receipt_id = None
        if isinstance(receipt, dict):
            raw_id = receipt.get("id")
            if isinstance(raw_id, str) and raw_id:
                receipt_id = raw_id

        def write() -> int:
            if receipt_id is not None:
                for row in self.conn.execute(
                    "SELECT receipt FROM action_log WHERE campaign_id=?",
                    (campaign_id,),
                ):
                    raw = row["receipt"]
                    if not raw:
                        continue
                    prior = json.loads(raw)
                    if isinstance(prior, dict) and prior.get("id") == receipt_id:
                        raise sqlite3.IntegrityError("duplicate receipt")
            row = self.conn.execute(
                "SELECT COALESCE(MAX(seq), 0) AS m FROM action_log WHERE campaign_id=?",
                (campaign_id,),
            ).fetchone()
            seq = int(row["m"] or 0) + 1
            self.conn.execute(
                """INSERT INTO action_log
                   (campaign_id, seq, ts, spec, ok, error, chooser, state, receipt)
                   VALUES (?,?,?,?,?,?,?,?,?)""",
                (campaign_id, seq, now(), json.dumps(spec, sort_keys=True, default=str),
                 1 if ok else 0, error, chooser, payload, receipt_payload),
            )
            return seq

        if self._tx_depth:
            return write()
        with self.conn:
            return write()

    @_serialized
    def last_action_seq(self, campaign_id: str) -> int:
        """The latest action-log sequence, without loading campaign fingerprints."""
        row = self.conn.execute(
            "SELECT COALESCE(MAX(seq), 0) AS m FROM action_log WHERE campaign_id=?",
            (campaign_id,),
        ).fetchone()
        if row is None:
            return 0
        try:
            return int(row["m"] or 0)
        except (KeyError, TypeError, IndexError):
            return int(row[0] or 0)

    def waiting_roll_seq(self, campaign_id: str) -> int | None:
        """The sequence of the latest waiting_roll receipt, without fingerprint blobs."""
        rows = self.conn.execute(
            """SELECT seq, receipt FROM action_log
               WHERE campaign_id=? ORDER BY seq DESC""",
            (campaign_id,),
        ).fetchall()
        for row in rows:
            raw = row["receipt"] if not isinstance(row, tuple) else row[1]
            if isinstance(raw, dict):
                receipt = raw
            elif isinstance(raw, str) and raw:
                receipt = json.loads(raw)
            else:
                continue
            if isinstance(receipt, dict) and receipt.get("status") == "waiting_roll":
                seq = row["seq"] if not isinstance(row, tuple) else row[0]
                return int(seq)
        return None

    @_serialized
    def load_action_log(self, campaign_id: str) -> list[dict]:
        if self._native is not None:
            return json.loads(self._native.load_action_log(campaign_id))
        # Read on this connection so a live writer sees its own commits.
        rows = self.conn.execute(
            """SELECT seq, ts, spec, ok, error, chooser, state, receipt FROM action_log
               WHERE campaign_id=? ORDER BY seq""",
            (campaign_id,),
        ).fetchall()
        out = []
        for r in rows:
            raw = r["state"]
            raw_receipt = r["receipt"]
            out.append({
                "seq": r["seq"],
                "ts": r["ts"],
                "spec": json.loads(r["spec"]),
                "ok": bool(r["ok"]),
                "error": r["error"],
                "chooser": r["chooser"],
                "state": json.loads(raw) if raw else None,
                "receipt": json.loads(raw_receipt) if raw_receipt else None,
            })
        return out

    @_serialized
    def event_rows(self, campaign_id: str) -> list[dict]:
        if self._native is not None:
            return json.loads(self._native.event_rows(campaign_id))
        rows = self.conn.execute(
            "SELECT id, ts, type, payload FROM event_log WHERE campaign_id=? ORDER BY rowid",
            (campaign_id,),
        ).fetchall()
        return [
            {"id": r["id"], "ts": r["ts"], "type": r["type"],
             "payload": json.loads(r["payload"] or "{}")}
            for r in rows
        ]

    def roll_rows(self, campaign_id: str) -> list[dict]:
        if self._native is not None:
            return json.loads(self._native.roll_rows(campaign_id))
        rows = self.conn.execute(
            """SELECT id, ts, actor, formula, total, dice, modifier, purpose, outcome
               FROM roll_log WHERE campaign_id=? ORDER BY rowid""",
            (campaign_id,),
        ).fetchall()
        return [
            {
                "id": r["id"], "ts": r["ts"], "actor": r["actor"], "formula": r["formula"],
                "total": r["total"], "dice": json.loads(r["dice"] or "[]"),
                "modifier": r["modifier"], "purpose": r["purpose"], "outcome": r["outcome"],
            }
            for r in rows
        ]

    def close(self) -> None:
        mirror = getattr(self, "mirror", None)
        if mirror is not None:
            try:
                mirror.close()
            except Exception:
                pass
        if self._native is not None:
            self._native.close()
            return
        self.conn.close()

    def __enter__(self) -> "StateStore":
        return self

    def __exit__(self, *exc) -> None:
        self.close()
