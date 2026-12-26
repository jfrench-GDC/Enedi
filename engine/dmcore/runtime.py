"""The table host for a pinned procedure plan.

A command names a campaign and a command id. The host resolves it against the
plan that campaign was pinned to, then writes the session, the command, the
events, and the outbox in one transaction. The same command returns the first
result. A different body under that id is refused. A seat's reply is a
projection: hidden values are absent, not blanked after the fact.

An event window orders listeners before the change is written. Apply writes
the delta once. Later stages cannot edit it.
"""

from __future__ import annotations

import copy
import hashlib
import json
import sqlite3
from typing import Any

from . import core_bridge
from .contract import digest_of
from .contract import _require_public
from .procedures import ProcedureError, Runner, _checked, view

def _sandbox_view(actor: str, target, document: dict) -> dict:
    """A host-supplied scene for an isolated try. The client does not invent it."""
    names = [actor]
    if target and str(target) not in names:
        names.append(str(target))
    for zone in document.get("zones") or []:
        starts = zone.get("starts") if isinstance(zone, dict) else None
        if isinstance(starts, dict):
            for name in starts:
                if name and str(name) not in names:
                    names.append(str(name))
    seats = []
    scene = []
    for name in names:
        kind = "pc" if name == actor else "enemy"
        seats.append({
            "id": name, "name": name, "kind": kind,
            "location": "try", "alive": True, "hidden": False,
        })
        scene.append({
            "id": name, "kind": kind, "alive": True,
            "location": "try", "hidden": False,
        })
    resources = {
        row["id"]: row
        for row in document.get("resources") or []
        if isinstance(row, dict) and row.get("id")
    }
    tracks = {
        row["id"]: row
        for row in document.get("tracks") or []
        if isinstance(row, dict) and row.get("id")
    }
    zones = {}
    for zone in document.get("zones") or []:
        if not isinstance(zone, dict) or not zone.get("id"):
            continue
        zone_id = zone["id"]
        if zone.get("owner") == "personal":
            starts = zone.get("starts") if isinstance(zone.get("starts"), dict) else {}
            for name in names:
                cards = starts.get(name, zone.get("initial") or [])
                zones[f"{name}/{zone_id}"] = list(cards)
        else:
            zones[zone_id] = list(zone.get("initial") or [])
    profile = {
        row["id"]: row.get("initial")
        for row in document.get("values") or []
        if isinstance(row, dict) and row.get("id")
    }
    return {
        "actor": actor,
        "kind": "pc",
        "location": "try",
        "alive": True,
        "present": True,
        "ended": False,
        "seats": seats,
        "scene_actors": scene,
        "procedures": list(document.get("procedures") or []),
        "resources": resources,
        "tracks": tracks,
        "zones": zones,
        "zone_meta": list(document.get("zones") or []),
        "cards": list(document.get("cards") or []),
        "instruments": list(document.get("instruments") or []),
        "profile": profile,
        "values": {},
    }


def _connection_path(connection) -> str | None:
    """Filesystem path for a sqlite connection, when it is not in-memory."""
    try:
        row = connection.execute("PRAGMA database_list").fetchone()
    except Exception:
        return None
    if row is None:
        return None
    path = row[2] if not isinstance(row, sqlite3.Row) else row["file"]
    if not path or path == ":memory:":
        return None
    return str(path)


def _ensure_executor(conn) -> None:
    """A save records its executor. Older files, and blank cells, stay on Python."""
    names = {row[1] for row in conn.execute("PRAGMA table_info(procedure_sessions)")}
    if not names:
        return
    if "executor" not in names:
        conn.execute(
            "ALTER TABLE procedure_sessions ADD COLUMN executor TEXT NOT NULL DEFAULT 'python'"
        )
    conn.execute(
        "UPDATE procedure_sessions SET executor = 'python' WHERE executor IS NULL OR executor = ''"
    )


LIMITS = {"frames": 32, "iterations": 256, "events": 1024, "instructions": 10000}
STAGES = ("propose", "replace", "before", "apply", "after", "close")


def settle(proposed: int, listeners: list, *, lineage: str = "event") -> dict:
    """Order one proposed change. Each listener runs at most once on this lineage."""
    delta = int(proposed)
    committed = None
    used = set()
    trace = []
    by_stage = {stage: [] for stage in STAGES}
    for row in listeners:
        stage = row.get("stage") or "before"
        if stage not in by_stage:
            raise ProcedureError(f"unknown window {stage}")
        by_stage[stage].append(row)
    for stage in STAGES:
        if stage == "propose":
            trace.append({"stage": stage, "delta": delta})
            continue
        if stage == "apply":
            committed = delta
            trace.append({"stage": stage, "delta": committed})
            continue
        rows = list(by_stage[stage])
        if not rows:
            trace.append({"stage": stage, "stop": "empty", "delay": 0})
            if stage == "close":
                trace.append({"stage": stage, "delta": committed if committed is not None else delta})
            continue
        if stage == "before":
            rows.sort(key=lambda row: (
                0 if row.get("mandatory", True) else 1,
                -int(row.get("priority") or 0),
                str(row.get("source") or ""),
                str(row.get("id") or ""),
            ))
        else:
            rows.sort(key=lambda row: (str(row.get("source") or ""), str(row.get("id") or "")))
        for row in rows:
            key = (lineage, stage, str(row.get("source") or ""), str(row.get("id") or ""))
            if key in used:
                continue
            if row.get("once", True) and (lineage, str(row.get("source") or ""), str(row.get("id") or "")) in {
                (item[0], item[2], item[3]) for item in used
            }:
                continue
            if row.get("pass"):
                trace.append({
                    "stage": stage, "id": row.get("id"), "passed": True,
                    "uses": int(row.get("uses") or 0),
                })
                continue
            used.add(key)
            if stage in ("after", "close") and committed is not None and "set" in row:
                trace.append({"stage": stage, "id": row.get("id"), "refused": "committed"})
                continue
            if "replace" in row and stage == "replace":
                delta = int(row["replace"])
            elif "add" in row and stage != "close":
                delta += int(row["add"])
            trace.append({"stage": stage, "id": row.get("id"), "delta": delta})
        if stage == "close":
            trace.append({"stage": stage, "delta": committed if committed is not None else delta})
    return {"proposed": int(proposed), "value": committed if committed is not None else delta, "trace": trace}


def reserve(balances: dict, claims: dict, claim_id: str, payer: str, bundle: dict) -> dict:
    """Hold a whole cost, or hold none of it. The same claim returns its receipt."""
    if claim_id in claims:
        return claims[claim_id]
    for resource, amount in bundle.items():
        if isinstance(amount, bool) or int(amount) < 0 or int(balances.get(resource, 0)) < int(amount):
            return {"ok": False, "reason": "unaffordable", "claim": claim_id, "balances": dict(balances)}
    for resource, amount in bundle.items():
        balances[resource] = int(balances[resource]) - int(amount)
    receipt = {
        "ok": True, "claim": claim_id, "payer": payer,
        "bundle": {key: int(value) for key, value in bundle.items()},
        "disposition": "reserved", "balances": dict(balances),
    }
    claims[claim_id] = receipt
    return receipt


def dispose(balances: dict, claims: dict, claim_id: str, disposition: str) -> dict:
    """Pay, release, or refund a claim. A repeat returns the first disposition."""
    receipt = claims.get(claim_id)
    if receipt is None or not receipt.get("ok"):
        raise ProcedureError("MISSING_REFERENCE")
    current = receipt["disposition"]
    if current == disposition:
        return receipt
    if current == "reserved" and disposition == "paid":
        receipt = {**receipt, "disposition": "paid", "balances": dict(balances)}
    elif current == "reserved" and disposition == "released":
        for resource, amount in receipt["bundle"].items():
            balances[resource] = int(balances.get(resource, 0)) + int(amount)
        receipt = {**receipt, "disposition": "released", "balances": dict(balances)}
    elif current == "paid" and disposition == "refunded":
        for resource, amount in receipt["bundle"].items():
            balances[resource] = int(balances.get(resource, 0)) + int(amount)
        receipt = {**receipt, "disposition": "refunded", "balances": dict(balances)}
    else:
        return claims[claim_id]
    claims[claim_id] = receipt
    return receipt


def make_effect(effect_id: str, definition: str, source: str, controller: str, field: str, **extra) -> dict:
    """One modifier. Source and expiry stay on the record."""
    stage = extra.get("stage") or "add"
    if stage not in ("scale", "floor", "add", "outcome"):
        raise ProcedureError("ambiguous stage")
    return {
        "id": effect_id,
        "definition": definition,
        "source": source,
        "controller": controller,
        "subjects": list(extra.get("subjects") or []),
        "layer": extra.get("layer") or "arithmetic",
        "priority": int(extra.get("priority") or 0),
        "sequence": int(extra.get("sequence") or 0),
        "expiry": extra.get("expiry") or "removed",
        "uses": extra.get("uses"),
        "stack": extra.get("stack") or source,
        "visibility": extra.get("visibility") or "public",
        "field": field,
        "add": int(extra.get("add") or 0),
        "by": extra.get("by"),
        "stage": stage,
        "floor": extra.get("floor"),
        "cap": extra.get("cap"),
        "outcome": extra.get("outcome"),
        "expired": bool(extra.get("expired")),
        "listen": extra.get("listen"),
        "rounds": extra.get("rounds"),
    }


def effect_indexes(effects: list) -> dict:
    listeners: dict = {}
    modifiers: dict = {}
    for row in effects:
        listen = row.get("listen") if isinstance(row.get("listen"), dict) else {}
        if listen.get("event") and listen.get("window"):
            listeners.setdefault((listen["event"], listen["window"]), []).append(row["id"])
        if row.get("field"):
            modifiers.setdefault(row["field"], []).append(row["id"])
    return {"listeners": listeners, "modifiers": modifiers}


def scan_effects(effects: list) -> dict:
    """The same coverage, built by walking every record rather than the index."""
    listeners: dict = {}
    modifiers: dict = {}
    for row in list(effects):
        listen = row.get("listen") or {}
        event = listen.get("event") if isinstance(listen, dict) else None
        window = listen.get("window") if isinstance(listen, dict) else None
        if event and window:
            key = (event, window)
            listeners[key] = list(listeners.get(key) or []) + [row["id"]]
        field = row.get("field")
        if field:
            modifiers[field] = list(modifiers.get(field) or []) + [row["id"]]
    return {"listeners": listeners, "modifiers": modifiers}


def load_effects(effects: list) -> dict:
    rows = copy.deepcopy(effects)
    built = effect_indexes(rows)
    if built != scan_effects(rows):
        raise ProcedureError("index mismatch")
    return {"effects": rows, "indexes": built}


def recalculate(base, modifiers: list) -> dict:
    """Start from the captured base. An expired modifier is not applied again."""
    if isinstance(base, bool) or not isinstance(base, (int, float)):
        raise ProcedureError("a boolean is not a number")
    active = [row for row in modifiers if not row.get("expired")]
    for row in active:
        if (row.get("stage") or "add") not in ("scale", "floor", "add", "outcome"):
            raise ProcedureError("ambiguous stage")
    floors = [int(row["floor"]) for row in active if row.get("floor") is not None]
    caps = [int(row["cap"]) for row in active if row.get("cap") is not None]
    if floors and caps and max(floors) > min(caps):
        raise ProcedureError("contradictory bounds")
    value = base
    trace = [{"operand": "base", "value": base}]
    outcome = None
    for stage in ("scale", "floor", "add"):
        for row in active:
            if (row.get("stage") or "add") != stage:
                continue
            if stage == "scale":
                value = value * row["by"]
            elif stage == "floor":
                value = int(value) if float(value).is_integer() else int(value // 1)
            else:
                value = value + int(row.get("add") or 0)
            trace.append({"operand": row["id"], "source": row["source"], "value": value})
    if isinstance(value, float):
        if not float(value).is_integer():
            raise ProcedureError("ambiguous stage")
        value = int(value)
    for bound in floors:
        if value < bound:
            value = bound
            trace.append({"operand": "floor", "value": value})
    for bound in caps:
        if value > bound:
            value = bound
            trace.append({"operand": "cap", "value": value})
    for row in active:
        if row.get("outcome"):
            outcome = row["outcome"]
    return {"base": base, "value": value, "trace": trace, "outcome": outcome}


def suppress(capture: dict, modifiers: list, effect_id: str) -> dict:
    """Drop one modifier. The captured dice stay."""
    result = recalculate(capture["base"], [row for row in modifiers if row["id"] != effect_id])
    result["dice"] = copy.deepcopy(capture.get("dice"))
    return result


def stack_effects(effects: list, incoming: dict, policy: str) -> list:
    if policy not in ("accumulate", "refresh", "replace", "highest", "unique"):
        raise ProcedureError(f"unknown stack {policy}")
    matches = [
        row for row in effects
        if row.get("stack") == incoming.get("stack") and row.get("field") == incoming.get("field")
    ]
    rest = [row for row in effects if row not in matches]
    if policy == "accumulate":
        return list(effects) + [incoming]
    if policy == "unique":
        if any(row.get("source") == incoming.get("source") for row in matches):
            raise ProcedureError("unique per source")
        return list(effects) + [incoming]
    if policy == "refresh":
        updated = []
        found = False
        for row in effects:
            if row.get("source") == incoming.get("source") and row in matches:
                copy_row = dict(row)
                copy_row["expiry"] = incoming.get("expiry")
                copy_row["rounds"] = incoming.get("rounds")
                updated.append(copy_row)
                found = True
            else:
                updated.append(row)
        if not found:
            updated.append(incoming)
        return updated
    if policy == "replace":
        higher = [row for row in matches if int(row.get("priority") or 0) > int(incoming.get("priority") or 0)]
        if higher:
            return list(effects)
        return rest + [incoming]
    best = max([int(row.get("add") or 0) for row in matches] + [int(incoming.get("add") or 0)])
    chosen = incoming if int(incoming.get("add") or 0) == best else max(matches, key=lambda row: int(row.get("add") or 0))
    return rest + [chosen]


def require_acyclic(graph: dict) -> None:
    visiting: list[str] = []

    def walk(node: str) -> None:
        if node in visiting:
            path = visiting[visiting.index(node):] + [node]
            raise ProcedureError("cycle " + " -> ".join(path))
        if node in seen:
            return
        visiting.append(node)
        for dep in graph.get(node) or []:
            walk(dep)
        visiting.pop()
        seen.add(node)

    seen: set[str] = set()
    for node in graph:
        walk(node)


def expire_effect(effect: dict, events: list) -> dict:
    if effect.get("expired"):
        return effect
    effect["expired"] = True
    events.append({"id": "expired", "source": effect["source"], "effect": effect["id"]})
    return effect


def commit_total(sheet: dict, total: int) -> dict:
    if sheet.get("settled"):
        raise ProcedureError("P4")
    sheet["settled"] = True
    sheet["total"] = total
    return sheet


def read_derived(state: dict, base, modifiers: list) -> dict:
    """A read does not spend a charge, replay a check, or reveal a hidden fact."""
    before = copy.deepcopy(state)
    result = recalculate(base, modifiers)
    if state != before:
        raise ProcedureError("a read changed state")
    return result


def consequences(delta: dict, rules: list) -> list:
    """Only an actual change fires a rule, and only at that rule's boundary."""
    fired = []
    for rule in rules:
        if rule.get("field") != delta.get("field"):
            continue
        if rule.get("boundary") != delta.get("boundary"):
            continue
        if not delta.get("amount"):
            continue
        fired.append(rule["id"])
    return fired


class Round:
    """One round. Budgets refresh only when the schedule says the round turned."""

    def __init__(self, round_id: str, seats: list):
        self.id = round_id
        self.seats = list(seats)
        self.cursor = 0
        self.passed: set[str] = set()
        self.budgets = {seat: 1 for seat in seats}
        self.eliminated: set[str] = set()
        self.extra: list[str] = []
        self.phase = "open"

    def order(self) -> list:
        return [seat for seat in self.seats if seat not in self.eliminated]

    def skip(self, seat: str, hooks: list) -> list:
        """A skipped turn runs only the cleanup marked for a skip."""
        self.passed.add(seat)
        return [hook for hook in hooks if hook.get("on_skip") and hook.get("seat") in (None, seat)]

    def extra_turn(self, seat: str) -> str:
        turn_id = f"{self.id}:{seat}:{len(self.extra) + 1}"
        self.extra.append(turn_id)
        return turn_id

    def eliminate(self, seat: str) -> None:
        self.eliminated.add(seat)
        self.passed.discard(seat)

    def spend(self, seat: str) -> None:
        if seat in self.eliminated:
            raise ProcedureError("ACTION_ILLEGAL")
        if self.budgets.get(seat, 0) < 1:
            raise ProcedureError("unaffordable")
        self.budgets[seat] -= 1

    def boundary(self) -> None:
        """The schedule moved. Each remaining seat receives a new action."""
        self.cursor += 1
        self.passed.clear()
        for seat in self.order():
            self.budgets[seat] = 1
        self.phase = f"round-{self.cursor}"


def resolve_endings(flags: list, precedence: list) -> str | None:
    """Two endings at once. The precedence table picks one."""
    active = set(flags)
    for name in precedence:
        if name in active:
            return name
    if active:
        raise ProcedureError("unresolved ending")
    return None


class Group:
    """Simultaneous answers. Arrival order does not decide the result."""

    def __init__(self, group_id: str, seats: list, snapshot: dict):
        self.group_id = group_id
        self.seats = list(seats)
        self.snapshot = copy_snapshot(snapshot)
        self.answers: dict[str, Any] = {}
        self.settled = None

    def answer(self, seat: str, choice: Any) -> dict:
        if seat not in self.seats:
            raise ProcedureError("ACTION_ILLEGAL")
        if self.settled is not None:
            return self.settled
        if seat in self.answers and self.answers[seat] != choice:
            raise ProcedureError("reused command")
        self.answers[seat] = choice
        if len(self.answers) < len(self.seats):
            return {"status": "waiting", "group": self.group_id, "answered": sorted(self.answers)}
        ordered = [(seat_id, self.answers[seat_id]) for seat_id in self.seats]
        self.settled = {
            "status": "completed",
            "group": self.group_id,
            "answers": ordered,
            "snapshot": self.snapshot,
        }
        return self.settled


def copy_snapshot(snapshot: dict) -> dict:
    return json.loads(json.dumps(snapshot))


class Archive:
    """Procedure rows on a SQLite connection.

    A campaign passes its own connection, so a command commits the procedure
    records with the campaign. An isolated try still opens a file of its own.
    """

    def __init__(self, path: str):
        self.path = path
        self._native = None
        self._store_native = None
        self.isolated = True
        try:
            import enedi_core
            native_cls = getattr(enedi_core, "NativeArchive", None)
        except ImportError:
            native_cls = None
        if callable(native_cls):
            from .state import _RustConn
            self._native = native_cls(path)
            self.conn = _RustConn(self._native, archive=True)
            return
        if path and path != ":memory:":
            raise RuntimeError(
                "A file-backed archive needs the native store. "
                "Python SQLite cannot write a live archive file."
            )
        self.conn = sqlite3.connect(path)
        self.conn.row_factory = sqlite3.Row
        self.conn.execute("PRAGMA foreign_keys=ON")
        self._migrate()

    def close(self) -> None:
        """Release an isolated archive file. A shared campaign connection stays open."""
        if not self.isolated:
            return
        closer = getattr(self.conn, "close", None)
        if callable(closer):
            closer()

    @classmethod
    def on(cls, connection) -> "Archive":
        """Use the caller's connection. Do not open a second database."""
        archive = cls.__new__(cls)
        archive.conn = connection
        archive.isolated = False
        archive.path = _connection_path(connection)
        archive._native = None
        archive._store_native = getattr(connection, "_native", None)
        if archive._store_native is not None and hasattr(archive._store_native, "archive_session"):
            return archive
        if connection.row_factory is None:
            connection.row_factory = sqlite3.Row
        archive._migrate()
        return archive

    def _migrate(self) -> None:
        self.conn.executescript(
            """
            CREATE TABLE IF NOT EXISTS procedure_plans (
                digest TEXT PRIMARY KEY,
                compiler INTEGER NOT NULL,
                catalogue TEXT NOT NULL,
                document TEXT NOT NULL,
                source TEXT NOT NULL,
                operations TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS procedure_sessions (
                campaign_id TEXT PRIMARY KEY,
                digest TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                phase TEXT NOT NULL,
                session TEXT NOT NULL,
                random_state TEXT NOT NULL,
                budgets TEXT NOT NULL,
                executor TEXT NOT NULL DEFAULT 'python'
            );
            CREATE TABLE IF NOT EXISTS procedure_commands (
                campaign_id TEXT NOT NULL,
                command_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                request_digest TEXT NOT NULL,
                result TEXT NOT NULL,
                receipt TEXT NOT NULL,
                PRIMARY KEY (campaign_id, command_id)
            );
            CREATE TABLE IF NOT EXISTS procedure_events (
                campaign_id TEXT NOT NULL,
                seq INTEGER NOT NULL,
                ordinal INTEGER NOT NULL,
                visibility TEXT NOT NULL,
                body TEXT NOT NULL,
                PRIMARY KEY (campaign_id, seq, ordinal)
            );
            CREATE TABLE IF NOT EXISTS procedure_outbox (
                event_id TEXT NOT NULL,
                sink TEXT NOT NULL,
                state TEXT NOT NULL,
                PRIMARY KEY (event_id, sink)
            );
            """
        )
        _ensure_executor(self.conn)
        self.conn.commit()

    def put_plan(self, published: dict) -> None:
        if self._store_native is not None:
            self._store_native.archive_put_plan(json.dumps(published, sort_keys=True, default=str))
            return
        if self._native is not None:
            self._native.put_plan(json.dumps(published, sort_keys=True, default=str))
            return
        plan = published["plan"]
        with self.conn:
            self.conn.execute(
                """
                INSERT OR IGNORE INTO procedure_plans
                    (digest, compiler, catalogue, document, source, operations)
                VALUES (?, ?, ?, ?, ?, ?)
                """,
                (
                    published["digest"],
                    int(plan["compiler"]),
                    plan["catalogue_digest"],
                    json.dumps(plan["document"]),
                    json.dumps(plan["source"]),
                    json.dumps(plan["operations"]),
                ),
            )

    def plan_document(self, digest: str):
        if self._store_native is not None:
            return json.loads(self._store_native.archive_plan_document(digest))
        if self._native is not None:
            return json.loads(self._native.plan_document(digest))
        row = self.conn.execute(
            "SELECT document FROM procedure_plans WHERE digest = ?", (digest,)
        ).fetchone()
        return json.loads(row["document"]) if row else None

    def put_session(self, campaign_id: str, session_row: dict) -> None:
        """Write or replace one procedure session through the native archive handle."""
        payload = json.dumps(session_row, sort_keys=True, default=str)
        if self._store_native is not None:
            self._store_native.archive_put_session(campaign_id, payload)
            return
        if self._native is not None:
            self._native.put_session(campaign_id, payload)
            return
        with self.conn:
            self.conn.execute(
                """
                INSERT INTO procedure_sessions
                    (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(campaign_id) DO UPDATE SET
                    digest = excluded.digest,
                    sequence = excluded.sequence,
                    phase = excluded.phase,
                    session = excluded.session,
                    random_state = excluded.random_state,
                    budgets = excluded.budgets,
                    executor = excluded.executor
                """,
                (
                    campaign_id,
                    session_row["digest"],
                    int(session_row["sequence"]),
                    session_row.get("phase") or "running",
                    json.dumps(session_row.get("session") or {}),
                    json.dumps(session_row.get("random_state") or {}),
                    json.dumps(session_row.get("budgets") or {}),
                    session_row.get("executor") or "python",
                ),
            )

    def seed_session(self, campaign_id: str, digest: str, executor: str, budgets: dict) -> None:
        """Write one procedure session through the native archive handle."""
        payload = json.dumps(budgets, sort_keys=True, default=str)
        if self._store_native is not None:
            self._store_native.archive_seed_session(campaign_id, digest, executor, payload)
            return
        if self._native is not None:
            self._native.seed_session(campaign_id, digest, executor, payload)
            return
        with self.conn:
            self.conn.execute(
                """
                INSERT INTO procedure_sessions
                    (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
                VALUES (?, ?, 1, 'completed', '{}', '{}', ?, ?)
                """,
                (campaign_id, digest, payload, executor),
            )

    def note_command(self, campaign_id: str, command_row: dict) -> None:
        """Record a proposal or confirmation without touching the open session."""
        if self._store_native is not None:
            self._store_native.archive_note_command(
                campaign_id, json.dumps(command_row, sort_keys=True, default=str),
            )
            return
        if self._native is not None:
            self._native.note_command(
                campaign_id, json.dumps(command_row, sort_keys=True, default=str),
            )
            return
        with self.conn:
            self.conn.execute(
                """
                INSERT INTO procedure_commands
                    (campaign_id, command_id, kind, request_digest, result, receipt)
                VALUES (?, ?, ?, ?, ?, ?)
                """,
                (
                    campaign_id,
                    command_row["command_id"],
                    command_row["kind"],
                    command_row["request"],
                    json.dumps(command_row["stored"]),
                    command_row["receipt"],
                ),
            )

    def command(self, campaign_id: str, command_id: str):
        if self._store_native is not None:
            return json.loads(self._store_native.archive_command(campaign_id, command_id))
        if self._native is not None:
            return json.loads(self._native.command(campaign_id, command_id))
        row = self.conn.execute(
            """
            SELECT request_digest, result, receipt FROM procedure_commands
            WHERE campaign_id = ? AND command_id = ?
            """,
            (campaign_id, command_id),
        ).fetchone()
        if row is None:
            return None
        return {
            "request": row["request_digest"],
            "result": json.loads(row["result"]),
            "receipt": row["receipt"],
        }

    def session(self, campaign_id: str):
        if self._store_native is not None:
            return json.loads(self._store_native.archive_session(campaign_id))
        if self._native is not None:
            return json.loads(self._native.session(campaign_id))
        row = self.conn.execute(
            "SELECT * FROM procedure_sessions WHERE campaign_id = ?", (campaign_id,)
        ).fetchone()
        if row is None:
            return None
        return {
            "digest": row["digest"],
            "sequence": row["sequence"],
            "phase": row["phase"],
            "session": json.loads(row["session"]),
            "random_state": json.loads(row["random_state"]),
            "budgets": json.loads(row["budgets"]),
            "executor": row["executor"] if "executor" in row.keys() else "python",
        }

    def stored_executor(self, campaign_id: str) -> str | None:
        """The executor pinned by the first command. None before that command."""
        if self._store_native is not None:
            row = self.session(campaign_id)
            if row is None:
                return None
            return str(row.get("executor") or "python")
        if self._native is not None:
            return self._native.stored_executor(campaign_id)
        row = self.session(campaign_id)
        if row is None:
            return None
        return str(row.get("executor") or "python")

    def events(self, campaign_id: str, seq: int) -> list:
        if self._store_native is not None:
            return json.loads(self._store_native.archive_events(campaign_id, int(seq)))
        if self._native is not None:
            return json.loads(self._native.events(campaign_id, int(seq)))
        rows = self.conn.execute(
            """
            SELECT body FROM procedure_events
            WHERE campaign_id = ? AND seq = ?
            ORDER BY ordinal
            """,
            (campaign_id, seq),
        ).fetchall()
        return [json.loads(row["body"]) for row in rows]

    def commands_of_kind(self, campaign_id: str, kind: str) -> list:
        if self._store_native is not None:
            return json.loads(self._store_native.archive_commands_of_kind(campaign_id, kind))
        if self._native is not None:
            return json.loads(self._native.commands_of_kind(campaign_id, kind))
        rows = self.conn.execute(
            """
            SELECT command_id, kind, request_digest, result, receipt
            FROM procedure_commands
            WHERE campaign_id = ? AND kind = ?
            ORDER BY command_id
            """,
            (campaign_id, kind),
        ).fetchall()
        return [
            {
                "command_id": row["command_id"],
                "kind": row["kind"],
                "request": row["request_digest"],
                "result": json.loads(row["result"]),
                "receipt": row["receipt"],
            }
            for row in rows
        ]

    def campaign_seed(self, campaign_id: str) -> int:
        if self._store_native is not None:
            seed = self._store_native.campaign_seed(campaign_id)
            if seed is None:
                return 1
            return int(seed) & 0x7FFFFFFF or 1
        try:
            row = self.conn.execute(
                "SELECT seed FROM campaigns WHERE id = ?",
                (campaign_id,),
            ).fetchone()
        except sqlite3.Error:
            return 1
        if row is None or row["seed"] is None:
            return 1
        return int(row["seed"]) & 0x7FFFFFFF or 1

    def commit_turn(self, campaign_id: str, session_row: dict, command_row: dict, events: list, *, pending=None, crash: bool = False) -> None:
        """Session, receipt, events, outbox, and any staged campaign rows commit once."""
        if self._store_native is not None or self._native is not None:
            handle = self._store_native or self._native
            method = (
                handle.archive_commit_turn
                if self._store_native is not None
                else handle.commit_turn
            )
            try:
                method(
                    campaign_id,
                    json.dumps(session_row, sort_keys=True, default=str),
                    json.dumps(command_row, sort_keys=True, default=str),
                    json.dumps(events, sort_keys=True, default=str),
                    None if pending is None else json.dumps(pending, sort_keys=True, default=str),
                    bool(crash),
                )
            except Exception as exc:
                raise ProcedureError(str(exc)) from exc
            return
        with self.conn:
            self.conn.execute(
                """
                INSERT INTO procedure_commands
                    (campaign_id, command_id, kind, request_digest, result, receipt)
                VALUES (?, ?, ?, ?, ?, ?)
                """,
                (
                    campaign_id,
                    command_row["command_id"],
                    command_row["kind"],
                    command_row["request"],
                    json.dumps(command_row["stored"]),
                    command_row["receipt"],
                ),
            )
            self.conn.execute(
                """
                INSERT INTO procedure_sessions
                    (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(campaign_id) DO UPDATE SET
                    sequence = excluded.sequence,
                    phase = excluded.phase,
                    session = excluded.session,
                    random_state = excluded.random_state,
                    budgets = excluded.budgets,
                    executor = excluded.executor
                """,
                (
                    campaign_id,
                    session_row["digest"],
                    session_row["sequence"],
                    session_row["phase"],
                    json.dumps(session_row["session"]),
                    json.dumps(session_row["random_state"]),
                    json.dumps(session_row["budgets"]),
                    session_row.get("executor") or "python",
                ),
            )
            for ordinal, event in enumerate(events):
                event_id = f"{campaign_id}:{session_row['sequence']}:{ordinal}"
                self.conn.execute(
                    """
                    INSERT INTO procedure_events
                        (campaign_id, seq, ordinal, visibility, body)
                    VALUES (?, ?, ?, ?, ?)
                    """,
                    (
                        campaign_id,
                        session_row["sequence"],
                        ordinal,
                        event.get("visibility", "public"),
                        json.dumps(event),
                    ),
                )
                self.conn.execute(
                    """
                    INSERT INTO procedure_outbox (event_id, sink, state)
                    VALUES (?, 'table', 'pending')
                    """,
                    (event_id,),
                )
            self._write_pending(campaign_id, pending)
            if crash:
                raise ProcedureError("crash")

    def _write_pending(self, campaign_id: str, pending) -> None:
        """Campaign rows staged for this command. They share its transaction."""
        if not pending:
            return
        entity = pending.get("entity")
        if entity:
            entity_id, data = entity
            self.conn.execute(
                "UPDATE entities SET data = ? WHERE campaign_id = ? AND id = ?",
                (json.dumps(data), campaign_id, entity_id),
            )
        edge = pending.get("edge")
        if edge:
            src, dst, relation = edge
            self.conn.execute(
                """
                INSERT INTO edges (campaign_id, src, dst, relation, data)
                VALUES (?, ?, ?, ?, '{}')
                """,
                (campaign_id, src, dst, relation),
            )

    def acknowledge(self, event_id: str, sink: str = "table") -> str:
        if self._store_native is not None:
            return self._store_native.archive_acknowledge(event_id, sink)
        if self._native is not None:
            return self._native.acknowledge(event_id, sink)
        with self.conn:
            self.conn.execute(
                """
                UPDATE procedure_outbox SET state = 'acked'
                WHERE event_id = ? AND sink = ?
                """,
                (event_id, sink),
            )
        row = self.conn.execute(
            "SELECT state FROM procedure_outbox WHERE event_id = ? AND sink = ?",
            (event_id, sink),
        ).fetchone()
        return row["state"] if row else ""

    def counts(self) -> dict:
        if self._store_native is not None:
            return json.loads(self._store_native.archive_counts())
        if self._native is not None:
            return json.loads(self._native.counts())
        def count(table: str) -> int:
            return self.conn.execute(f"SELECT COUNT(*) AS n FROM {table}").fetchone()["n"]
        return {
            "plans": count("procedure_plans"),
            "sessions": count("procedure_sessions"),
            "commands": count("procedure_commands"),
            "events": count("procedure_events"),
            "outbox": count("procedure_outbox"),
        }


def pin_campaign_plan(store, published: dict, scenario_digest: str) -> None:
    """A referenced plan is not replaced."""
    native = getattr(store, "_native", None)
    if native is not None:
        native.pin_plan(json.dumps(published, sort_keys=True, default=str), scenario_digest)
        return
    plan = published["plan"]
    store.conn.execute(
        """
        INSERT OR IGNORE INTO procedure_plans
            (digest, compiler, catalogue, document, source, operations, scenario_digest)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        """,
        (
            published["digest"],
            int(plan["compiler"]),
            plan["catalogue_digest"],
            json.dumps(plan["document"]),
            json.dumps(plan["source"]),
            json.dumps(plan["operations"]),
            scenario_digest,
        ),
    )
    store.conn.commit()


def commit_campaign_segment(store, campaign_id: str, session_row: dict, command_row: dict, events: list, *, crash: bool = False) -> str:
    """Session, receipt, events, and the campaign log commit together or not at all."""
    native = getattr(store, "_native", None)
    if native is not None:
        try:
            return native.commit_campaign_segment(
                campaign_id,
                json.dumps(session_row, sort_keys=True, default=str),
                json.dumps(command_row, sort_keys=True, default=str),
                json.dumps(events, sort_keys=True, default=str),
                bool(crash),
            )
        except Exception as exc:
            raise ProcedureError(str(exc)) from exc
    conn = store.conn
    conn.execute("BEGIN")
    try:
        conn.execute(
            """
            INSERT INTO procedure_commands (
                campaign_id, command_id, seat, kind, request_digest,
                base_version, outcome_version, input, result, receipt
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                campaign_id,
                command_row["command_id"],
                command_row.get("seat") or "",
                command_row["kind"],
                command_row["request"],
                int(command_row.get("base_version") or session_row["sequence"]),
                int(command_row.get("outcome_version") or session_row["sequence"]),
                json.dumps(command_row.get("input") or {}),
                json.dumps(command_row["stored"]),
                command_row["receipt"],
            ),
        )
        conn.execute(
            """
            INSERT INTO procedure_sessions (
                campaign_id, digest, sequence, phase, session, random_state,
                budgets, claims, effects, epochs, executor
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(campaign_id) DO UPDATE SET
                sequence = excluded.sequence,
                phase = excluded.phase,
                session = excluded.session,
                random_state = excluded.random_state,
                budgets = excluded.budgets,
                claims = excluded.claims,
                effects = excluded.effects,
                epochs = excluded.epochs,
                executor = excluded.executor
            """,
            (
                campaign_id,
                session_row["digest"],
                session_row["sequence"],
                session_row["phase"],
                json.dumps(session_row["session"]),
                json.dumps(session_row["random_state"]),
                json.dumps(session_row["budgets"]),
                json.dumps(session_row.get("claims") or {}),
                json.dumps(session_row.get("effects") or []),
                json.dumps(session_row.get("epochs") or {}),
                session_row.get("executor") or "python",
            ),
        )
        for ordinal, event in enumerate(events):
            event_id = f"{campaign_id}:{session_row['sequence']}:{ordinal}"
            conn.execute(
                """
                INSERT INTO procedure_events (
                    campaign_id, seq, ordinal, visibility, event_type, lineage,
                    causation, source_path, before_delta, after_delta, tape, body
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    campaign_id,
                    session_row["sequence"],
                    ordinal,
                    event.get("visibility", "public"),
                    event.get("type") or "",
                    event.get("lineage") or "",
                    event.get("causation") or command_row["command_id"],
                    event.get("source") or "",
                    json.dumps(event.get("before") or {}),
                    json.dumps(event.get("after") or {}),
                    event.get("tape") or "",
                    json.dumps(event),
                ),
            )
            conn.execute(
                """
                INSERT OR IGNORE INTO procedure_outbox (event_id, sink, state, sequence, retry)
                VALUES (?, 'table', 'pending', ?, 0)
                """,
                (event_id, session_row["sequence"]),
            )
            conn.execute(
                """
                INSERT INTO event_log (id, campaign_id, ts, type, payload)
                VALUES (?, ?, ?, 'procedure', ?)
                """,
                (
                    event_id,
                    campaign_id,
                    command_row["receipt"],
                    json.dumps({"receipt": command_row["receipt"]}),
                ),
            )
        if crash:
            raise ProcedureError("crash")
        conn.commit()
    except Exception:
        conn.rollback()
        raise
    return command_row["receipt"]


class Host:
    """One campaign. Commands are the only way in."""

    def __init__(self, archive: Archive, published: dict, *, campaign_id: str, listeners: list | None = None,
                 executor: str | None = None):
        self.archive = archive
        # A new campaign requires Rust. A saved campaign keeps the executor it started with.
        stored = archive.stored_executor(campaign_id)
        if executor is None:
            chosen = core_bridge.for_new_campaign() if stored is None else stored
        else:
            chosen = core_bridge.check(executor)
            if stored is not None and stored != chosen:
                raise ProcedureError(f"This campaign is pinned to the {stored} executor")
        self.executor = chosen
        self.published = published
        self.campaign_id = campaign_id
        self.listeners = list(listeners or [])
        self.pending = None
        self.crash_before_commit = False
        self.crash_after_commit = False
        if published["plan"]["catalogue_digest"] and published["digest"] != published["plan"]["digest"]:
            raise ProcedureError("PLAN_UNAVAILABLE")
        archive.put_plan(published)

    def command(self, command: dict) -> dict:
        command_id = str(command.get("command_id") or "")
        if not command_id:
            raise ProcedureError("a command needs an id")
        kind = command.get("kind")
        if kind not in ("start", "answer", "pass", "recover"):
            raise ProcedureError("unknown command")
        if not getattr(self.archive, "isolated", True) and ("seed" in command or "force" in command):
            raise ProcedureError("denied")
        request = digest_of({key: value for key, value in command.items() if key != "command_id"})
        existing = self.archive.command(self.campaign_id, command_id)
        if existing is not None:
            if existing["request"] != request:
                raise ProcedureError("reused command")
            return existing["result"]["response"]
        current = self.archive.session(self.campaign_id)
        if kind in ("answer", "pass") and "prompt_epoch" in command:
            # Check against the snapshot used for resolution, after receipt lookup.
            selections = [] if kind == "pass" else [command["choice"]["option"]]
            self._checked_answer({**command, "selections": selections}, command["seat"], current)
        if kind == "recover":
            if current is None or current["phase"] != "faulted":
                raise ProcedureError("nothing to recover")
        try:
            full = self._apply(command, current)
        except ProcedureError:
            raise
        response = _response(full, command.get("seat"))
        response["receipt"] = command_id
        if full.get("settled"):
            response["settled"] = full["settled"]
        elif self.listeners and full.get("status") == "completed":
            proposed = full.get("outputs", {}).get("total")
            if isinstance(proposed, int) and not isinstance(proposed, bool):
                response["settled"] = settle(proposed, self.listeners, lineage=command_id)
        if full.get("originals"):
            response["originals"] = full["originals"]
        sequence = 1 if current is None else current["sequence"] + 1
        budgets = dict(LIMITS if current is None else current["budgets"])
        used = len(full.get("trace") or [])
        budgets["instructions"] = max(0, int(budgets["instructions"]) - used)
        if len(full.get("events") or []) > LIMITS["events"]:
            raise ProcedureError("LIMIT_REACHED")
        phase = full.get("status") or "completed"
        if phase == "cancelled" and (full.get("reason") == "bounded"):
            phase = "faulted"
        events = list(full.get("events") or [])
        if not getattr(self.archive, "isolated", True):
            session = full.setdefault("session", {})
            session.setdefault("root_id", self._root_id())
        self.archive.commit_turn(
            self.campaign_id,
            {
                "digest": self.published["digest"],
                "sequence": sequence,
                "phase": phase,
                "session": full.get("session") or {},
                "random_state": (full.get("session") or {}).get("seed_state") or {},
                "budgets": budgets,
                "executor": self.executor,
            },
            {
                "command_id": command_id,
                "kind": kind,
                "request": request,
                "stored": {"response": response, "full": _stored_full(full)},
                "receipt": command_id,
            },
            events,
            pending=self.pending,
            crash=self.crash_before_commit,
        )
        self.pending = None
        if self.crash_after_commit:
            raise ProcedureError("crash")
        return response

    def accept_offer(self, offer: dict, *, seat: str) -> dict:
        """A seat's request. The host derives the actor and refuses a client total."""
        allowed = {
            "command_id", "campaign_id", "root_id", "seen_sequence",
            "prompt_epoch", "kind", "decision_id", "selections", "procedure",
        }
        unknown = [key for key in offer if key not in allowed]
        if unknown:
            raise ProcedureError("unknown field " + str(unknown[0]))
        if offer.get("campaign_id") not in (None, self.campaign_id):
            raise ProcedureError("campaign mismatch")
        kind = offer.get("kind")
        if kind not in ("start", "answer", "pass", "propose", "confirm", "rule", "intervene", "recover"):
            raise ProcedureError("unknown command")
        if kind in ("rule", "intervene") and seat != "gm":
            raise ProcedureError("denied")
        current = self.archive.session(self.campaign_id)
        if "seen_sequence" in offer and current is not None and int(offer["seen_sequence"]) != int(current["sequence"]):
            raise ProcedureError("revalidate")
        if kind in ("propose", "confirm"):
            return self._decision(offer, seat, kind)
        internal = {
            "command_id": str(offer.get("command_id") or ""),
            "kind": kind,
            "seat": seat,
            "procedure": offer.get("procedure"),
        }
        if kind in ("answer", "pass"):
            # Bind retries to the exact prompt even when a subsequent prompt
            # offers an identically named option.
            internal["prompt_epoch"] = offer.get("prompt_epoch")
            internal["decision_id"] = offer.get("decision_id")
            selections = offer.get("selections", [])
            if not isinstance(selections, list):
                raise ProcedureError("denied")
            if kind == "pass":
                if selections not in ([], ["pass"]):
                    raise ProcedureError("denied")
            elif len(selections) != 1:
                raise ProcedureError("denied")
            else:
                internal["choice"] = {"option": str(selections[0])}
        return self.command(internal)

    def _checked_answer(self, offer: dict, seat: str, current: dict | None) -> str:
        """The answer matches this prompt, or the campaign is left as it was."""
        if current is None or not str(current.get("phase") or "").startswith("waiting"):
            raise ProcedureError("nothing is waiting")
        pause = (current.get("session") or {}).get("pause") or {}
        decision = str(offer.get("decision_id") or "")
        if not decision or decision != str(pause.get("decision_id") or ""):
            raise ProcedureError("CHOICE_STALE")
        epoch = offer.get("prompt_epoch")
        if type(epoch) is not int or epoch != pause.get("prompt_epoch"):
            raise ProcedureError("CHOICE_STALE")
        if str(seat) != str(pause.get("recipient") or ""):
            raise ProcedureError("denied")
        selections = [str(item) for item in (offer.get("selections") or [])]
        handles = [str(item) for item in (pause.get("handles") or [])]
        if offer["kind"] == "pass":
            if not pause.get("optional") or "pass" not in handles:
                raise ProcedureError("denied")
            return "pass"
        if len(selections) == 1 and selections[0] in handles:
            return selections[0]
        if len(selections) == 1 and _in_domain(pause.get("external"), selections[0]):
            return selections[0]
        raise ProcedureError("denied")

    def _decision(self, offer: dict, seat: str, kind: str) -> dict:
        command_id = str(offer.get("command_id") or "")
        request = digest_of({key: value for key, value in offer.items() if key != "command_id"})
        existing = self.archive.command(self.campaign_id, command_id)
        if existing is not None:
            if existing["request"] != request:
                raise ProcedureError("reused command")
            return existing["result"]["response"]
        decision = str(offer.get("decision_id") or "")
        selections = list(offer.get("selections") or [])
        if not decision:
            raise ProcedureError("a proposal needs a decision")
        if kind == "confirm":
            proposal = self._proposal(decision, seat)
            if proposal is None or proposal["selections"] != selections:
                raise ProcedureError("denied")
        response = {
            "status": "confirmed" if kind == "confirm" else "proposed",
            "receipt": command_id,
            "decision_id": decision,
            "selections": selections,
        }
        self.archive.note_command(
            self.campaign_id,
            {
                "command_id": command_id,
                "kind": kind,
                "request": request,
                "stored": {"response": response, "seat": seat},
                "receipt": command_id,
            },
        )
        return response

    def _proposal(self, decision: str, seat: str):
        for row in self.archive.commands_of_kind(self.campaign_id, "propose"):
            stored = row.get("result") or {}
            response = stored.get("response") or {}
            if stored.get("seat") == seat and response.get("decision_id") == decision:
                return response
        return None

    def view(self, who: str) -> dict:
        current = self.archive.session(self.campaign_id)
        if current is None:
            return {"status": "requested", "events": [], "outputs": {}, "values": {}, "hidden": [], "who": who}
        sequence = current["sequence"]
        events = self.archive.events(self.campaign_id, sequence)
        session = current["session"]
        outputs = {}
        for frame in list(session.get("projection") or []) + list(session.get("frames") or []):
            outputs.update(frame.get("outputs") or {})
        return view({"status": current["phase"], "session": session, "events": events, "outputs": outputs}, who)

    def _start(self, command: dict, current: dict | None) -> dict:
        """Start the named procedure on this campaign.

        The seat on the command is the actor. A later start sees what the
        earlier one committed. A procedure kept in the document but left out
        of the public entry cannot be started from outside.
        """
        plan = self.published["plan"]
        procedure = str(command.get("procedure") or "")
        _require_public(plan, procedure)
        rows = plan["document"].get("procedures") or []
        if any(isinstance(row, dict) and "player_action" in row for row in rows) and not any(
            isinstance(row, dict) and row.get("id") == procedure and row.get("player_action")
            for row in rows
        ):
            raise ProcedureError("not a public procedure")
        inputs = dict(command.get("inputs") or {})
        inputs.pop("actor", None)
        seat = command.get("seat")
        actor = str(command.get("actor") or seat or "table")
        isolated = getattr(self.archive, "isolated", True)
        target = command.get("target")
        view = command.get("view")
        needs_scene = any(
            isinstance(row, dict)
            and row.get("id") == procedure
            and row.get("target") == "other_actor"
            for row in rows
        )
        if isolated and not isinstance(view, dict) and (target or needs_scene):
            view = _sandbox_view(actor, target, plan["document"])
        if current is not None and current.get("session") and current["phase"] in ("completed", "refused", "cancelled"):
            runner = Runner.from_dict(current["session"])
            runner.listeners = list(self.listeners)
            if isolated and command.get("force"):
                runner.force = {key: list(value) for key, value in command["force"].items()}
            if self.executor == core_bridge.RUST:
                play = {
                    "type": "play",
                    "procedure": procedure,
                    "actor": actor,
                    "inputs": inputs,
                    "listeners": list(self.listeners),
                    "id": command.get("command_id"),
                }
                if target:
                    play["target"] = target
                if isinstance(view, dict):
                    play["view"] = view
                return self._rust_command(runner.to_dict(), play)
            return core_bridge.start_runner(self.executor, runner, procedure, inputs, actor=actor)
        if self.executor == core_bridge.RUST:
            runner = Runner(
                _checked(plan["document"], plan["document"].get("revision")),
                seed=int(command.get("seed") or 1) if isolated else self._stream_seed(),
                force=command.get("force") if isolated else None,
                listeners=self.listeners,
            )
            play = {
                "type": "play",
                "procedure": procedure,
                "actor": actor,
                "inputs": inputs,
                "listeners": list(self.listeners),
                "id": command.get("command_id"),
            }
            if target:
                play["target"] = target
            if isinstance(view, dict):
                play["view"] = view
            return self._rust_command(runner.to_dict(), play)
        return core_bridge.run(
            self.executor,
            plan["document"],
            procedure,
            inputs,
            revision=plan["document"].get("revision"),
            seed=int(command.get("seed") or 1) if isolated else self._stream_seed(),
            force=command.get("force") if isolated else None,
            actor=actor,
            listeners=self.listeners,
        )

    def _root_id(self) -> str:
        """The root this host assigned. A client field does not choose it."""
        current = self.archive.session(self.campaign_id)
        if current is not None:
            root = (current.get("session") or {}).get("root_id")
            if root:
                return str(root)
        return "root-1"

    def _campaign_seed(self) -> int:
        return self.archive.campaign_seed(self.campaign_id)

    def _stream_seed(self) -> int:
        """One stream for this campaign seed and the host-assigned root."""
        material = f"{self._campaign_seed()}:{self._root_id()}".encode()
        digest = hashlib.sha256(material).digest()
        return int.from_bytes(digest[:4], "big") & 0x7FFFFFFF or 1

    def _apply(self, command: dict, current: dict | None) -> dict:
        kind = command["kind"]
        plan = self.published["plan"]
        if plan["digest"] != self.published["digest"]:
            raise ProcedureError("PLAN_UNAVAILABLE")
        if current and current["digest"] != plan["digest"]:
            raise ProcedureError("PLAN_UNAVAILABLE")
        if kind == "start":
            if current is not None and current["phase"] not in ("completed", "refused", "cancelled", "faulted"):
                raise ProcedureError("a decision is already open")
            if current is not None and current["phase"] == "faulted":
                raise ProcedureError("PLAN_UNAVAILABLE")
            return self._start(command, current)
        if kind == "recover":
            return {"status": "faulted", "reason": "bounded", "events": [], "outputs": {}, "trace": [], "session": current["session"]}
        if current is None or not str(current["phase"]).startswith("waiting"):
            raise ProcedureError("nothing is waiting")
        choice = {"reaction": "pass"} if kind == "pass" else command.get("choice")
        if choice is None:
            raise ProcedureError("an answer needs a choice")
        if self.executor == core_bridge.RUST:
            return self._rust_command(current["session"], {
                "type": "answer",
                "actor": command.get("seat"),
                "choice": choice,
                "id": command.get("command_id"),
                "break_after_pay": bool(command.get("break_after_pay")),
            })
        return core_bridge.resume(
            self.executor,
            {"session": current["session"]},
            choice,
            break_after_pay=bool(command.get("break_after_pay")),
        )

    def _rust_command(self, session: dict, command: dict) -> dict:
        """A rust-pinned host command is an `apply_command`."""
        body = {"schema": core_bridge.COMMAND_SCHEMA}
        body.update(command)
        if not body.get("id"):
            body.pop("id", None)
        return core_bridge.apply_command(core_bridge.RUST, session, body)


def _in_domain(external, raw: str) -> bool:
    """True when a selection is inside the prompt's declared domain."""
    if not isinstance(external, dict):
        return False
    allowed = external.get("allowed")
    if isinstance(allowed, list) and allowed:
        return any(
            (isinstance(item, dict) and str(item.get("id")) == raw) or str(item) == raw
            for item in allowed
        )
    domain = external.get("domain")
    if domain == "integer" or (isinstance(domain, dict) and domain.get("type") == "integer"):
        token = str(raw)
        if token.startswith("-"):
            token = token[1:]
        if not token.isdigit():
            return False
        number = int(raw)
        if isinstance(domain, dict):
            if "min" in domain and number < int(domain["min"]):
                return False
            if "max" in domain and number > int(domain["max"]):
                return False
        return True
    return False


def _response(full: dict, seat: str | None) -> dict:
    """Project a result for the seat the session already resolved.

    A named seat never receives the unfiltered output map. An empty view stays
    empty. The string ``gm`` is the granted role, and only that role skips the
    hidden-name filter. A command with no seat is the host's own sandbox run.
    """
    projected = view(full, seat or "table")
    projected["receipt"] = full.get("receipt")
    projected["spent"] = full.get("spent", 0)
    if seat is None:
        projected["outputs"] = projected.get("outputs") or dict(full.get("outputs") or {})
        return projected
    outputs = dict(projected.get("outputs") or {})
    if seat != "gm":
        hidden = set(projected.get("hidden") or [])
        outputs = {key: value for key, value in outputs.items() if key not in hidden}
    projected["outputs"] = outputs
    return projected


def _stored_full(full: dict) -> dict:
    """Enough to resume, without handing the caller a second copy of the rules."""
    return {
        "status": full.get("status"),
        "reason": full.get("reason"),
        "outputs": full.get("outputs") or {},
        "events": full.get("events") or [],
        "trace": full.get("trace") or [],
        "spent": full.get("spent", 0),
        "session": full.get("session") or {},
        "values": full.get("values") or {},
    }
