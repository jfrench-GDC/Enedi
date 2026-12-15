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

import json
import sqlite3
from typing import Any

from .contract import digest_of
from .contract import _require_public
from .procedures import ProcedureError, Runner, resume, run, view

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
    """Procedure campaigns, in their own tables. Opening one never migrates a table campaign."""

    def __init__(self, path: str):
        self.conn = sqlite3.connect(path)
        self.conn.row_factory = sqlite3.Row
        self.conn.execute("PRAGMA foreign_keys=ON")
        self._migrate()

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
                budgets TEXT NOT NULL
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
        self.conn.commit()

    def put_plan(self, published: dict) -> None:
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
        row = self.conn.execute(
            "SELECT document FROM procedure_plans WHERE digest = ?", (digest,)
        ).fetchone()
        return json.loads(row["document"]) if row else None

    def command(self, campaign_id: str, command_id: str):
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
        }

    def commit_turn(self, campaign_id: str, session_row: dict, command_row: dict, events: list) -> None:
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
                    (campaign_id, digest, sequence, phase, session, random_state, budgets)
                VALUES (?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(campaign_id) DO UPDATE SET
                    sequence = excluded.sequence,
                    phase = excluded.phase,
                    session = excluded.session,
                    random_state = excluded.random_state,
                    budgets = excluded.budgets
                """,
                (
                    campaign_id,
                    session_row["digest"],
                    session_row["sequence"],
                    session_row["phase"],
                    json.dumps(session_row["session"]),
                    json.dumps(session_row["random_state"]),
                    json.dumps(session_row["budgets"]),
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

    def acknowledge(self, event_id: str, sink: str = "table") -> str:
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
        def count(table: str) -> int:
            return self.conn.execute(f"SELECT COUNT(*) AS n FROM {table}").fetchone()["n"]
        return {
            "plans": count("procedure_plans"),
            "sessions": count("procedure_sessions"),
            "commands": count("procedure_commands"),
            "events": count("procedure_events"),
            "outbox": count("procedure_outbox"),
        }


class Host:
    """One campaign. Commands are the only way in."""

    def __init__(self, archive: Archive, published: dict, *, campaign_id: str, listeners: list | None = None):
        self.archive = archive
        self.published = published
        self.campaign_id = campaign_id
        self.listeners = list(listeners or [])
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
        request = digest_of({key: value for key, value in command.items() if key != "command_id"})
        existing = self.archive.command(self.campaign_id, command_id)
        if existing is not None:
            if existing["request"] != request:
                raise ProcedureError("reused command")
            return existing["result"]["response"]
        current = self.archive.session(self.campaign_id)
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
        self.archive.commit_turn(
            self.campaign_id,
            {
                "digest": self.published["digest"],
                "sequence": sequence,
                "phase": phase,
                "session": full.get("session") or {},
                "random_state": (full.get("session") or {}).get("seed_state") or {},
                "budgets": budgets,
            },
            {
                "command_id": command_id,
                "kind": kind,
                "request": request,
                "stored": {"response": response, "full": _stored_full(full)},
                "receipt": command_id,
            },
            events,
        )
        return response

    def view(self, who: str) -> dict:
        current = self.archive.session(self.campaign_id)
        if current is None:
            return {"status": "requested", "events": [], "outputs": {}, "values": {}, "hidden": [], "who": who}
        events = []
        sequence = current["sequence"]
        rows = self.archive.conn.execute(
            """
            SELECT body FROM procedure_events
            WHERE campaign_id = ? AND seq = ?
            ORDER BY ordinal
            """,
            (self.campaign_id, sequence),
        ).fetchall()
        for row in rows:
            events.append(json.loads(row["body"]))
        session = current["session"]
        outputs = {}
        for frame in session.get("frames") or []:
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
        inputs = dict(command.get("inputs") or {})
        inputs.pop("actor", None)
        seat = command.get("seat")
        actor = str(seat) if seat else "table"
        if current is not None and current.get("session") and current["phase"] in ("completed", "refused", "cancelled"):
            runner = Runner.from_dict(current["session"])
            runner.listeners = list(self.listeners)
            if command.get("force"):
                runner.force = {key: list(value) for key, value in command["force"].items()}
            return runner.start(procedure, inputs, actor=actor)
        return run(
            plan["document"],
            procedure,
            inputs,
            revision=plan["document"].get("revision"),
            seed=int(command.get("seed") or 1),
            force=command.get("force"),
            actor=actor,
            listeners=self.listeners,
        )

    def _apply(self, command: dict, current: dict | None) -> dict:
        kind = command["kind"]
        plan = self.published["plan"]
        if plan["digest"] != self.published["digest"]:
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
        return resume(
            {"session": current["session"]},
            choice,
            break_after_pay=bool(command.get("break_after_pay")),
        )


def _response(full: dict, seat: str | None) -> dict:
    projected = view(full, seat or "table")
    projected["receipt"] = full.get("receipt")
    projected["spent"] = full.get("spent", 0)
    projected["outputs"] = projected.get("outputs") or dict(full.get("outputs") or {})
    if seat and seat != "gm":
        hidden = set(projected.get("hidden") or [])
        projected["outputs"] = {key: value for key, value in projected["outputs"].items() if key not in hidden}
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
