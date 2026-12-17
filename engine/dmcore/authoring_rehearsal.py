"""Local Try It saves. Never mount this author-only API as a campaign endpoint.

The pinned document, seed and commands rebuild the Rust stack deterministically.
Reopening verifies the previous result. An atomic compare-and-swap consumes the
ticket even if two Studio processes attempt to answer it concurrently.
"""
from __future__ import annotations

import json
import sqlite3
from contextlib import closing
from uuid import uuid4

from .core_bridge import rehearse_authoring
from .procedures import ProcedureError


def _encode(data):
    return json.dumps(data, allow_nan=False, sort_keys=True, separators=(",", ":"))


def _view(key, result):
    return {"id": key, "plan_digest": result["plan_digest"], "receipt": result["receipts"][-1]}


def save_rehearsal(path, document: dict, case: dict) -> dict:
    """Start an isolated author test ending at a decision."""
    doc, inputs = _encode(document), _encode(case)
    result = rehearse_authoring(json.loads(doc), json.loads(inputs))
    receipts = result["receipts"]
    if not receipts:
        raise ProcedureError("Expected a pending choice")
    last = receipts[-1]
    if last.get("pending"):
        if any(not row["accepted"] for row in receipts):
            raise ProcedureError("Cannot save a refused command")
    elif last.get("accepted"):
        raise ProcedureError("Expected a pending choice")
    key = uuid4().hex
    with closing(sqlite3.connect(path)) as db, db:
        db.execute("""CREATE TABLE IF NOT EXISTS author_rehearsals(
            id TEXT PRIMARY KEY, document TEXT NOT NULL, inputs TEXT NOT NULL,
            result TEXT NOT NULL, revision INTEGER NOT NULL)""")
        db.execute("INSERT INTO author_rehearsals VALUES (?,?,?,?,0)",
                   (key, doc, inputs, _encode(result)))
    return _view(key, result)


def _load(db, key):
    row = db.execute("SELECT document,inputs,result,revision FROM author_rehearsals WHERE id=?",
                     (key,)).fetchone()
    if row is None:
        raise ProcedureError("Unknown rehearsal")
    return json.loads(row[0]), json.loads(row[1]), json.loads(row[2]), row[3]


def reopen_rehearsal(path, key: str) -> dict:
    with closing(sqlite3.connect(path)) as db:
        doc, case, saved, _ = _load(db, key)
    if _encode(rehearse_authoring(doc, case)) != _encode(saved):
        raise ProcedureError("Rehearsal replay mismatch")
    return _view(key, saved)


def answer_rehearsal(path, key: str, *, seat: str, ticket: int, option: str | None) -> dict:
    """Supply an option ID, or None to cancel. The seat comes from the local tester."""
    with closing(sqlite3.connect(path)) as db, db:
        doc, case, saved, revision = _load(db, key)
        if not saved["receipts"][-1].get("pending"):
            raise ProcedureError("No pending choice")
        cmd = {"kind": "cancel", "seat": seat, "ticket": ticket}
        if option is not None:
            cmd.update(kind="answer", option=option)
        case["commands"].append(cmd)
        result = rehearse_authoring(doc, case)
        prefix = {**result, "receipts": result["receipts"][:-1]}
        if _encode(prefix) != _encode(saved):
            raise ProcedureError("Rehearsal replay mismatch")
        last = result["receipts"][-1]
        if last.get("pending") and not last["accepted"]:
            raise ProcedureError(last["reason"])
        # A valid choice can cause the action to fail. Save that terminal rollback.
        updated = db.execute("""UPDATE author_rehearsals SET inputs=?,result=?,revision=revision+1
                                WHERE id=? AND revision=?""",
                             (_encode(case), _encode(result), key, revision))
        if updated.rowcount != 1:
            raise ProcedureError("Stale choice")
    return _view(key, result)


def main():
    import argparse
    from pathlib import Path

    parser = argparse.ArgumentParser(description="Rehearse a local authoring_v2 choice")
    parser.add_argument("database")
    commands = parser.add_subparsers(dest="command", required=True)
    start = commands.add_parser("start")
    start.add_argument("document", type=Path)
    start.add_argument("case", type=Path, help="Only the opening command is used")
    commands.add_parser("show").add_argument("id")
    for name in ("answer", "cancel"):
        reply = commands.add_parser(name)
        reply.add_argument("id")
        reply.add_argument("seat")
        reply.add_argument("ticket", type=int)
        if name == "answer":
            reply.add_argument("option")
    args = parser.parse_args()
    try:
        if args.command == "start":
            doc = json.loads(args.document.read_text(encoding="utf-8"))
            case = json.loads(args.case.read_text(encoding="utf-8"))
            case["commands"] = case["commands"][:1]
            view = save_rehearsal(args.database, doc, case)
        elif args.command == "show":
            view = reopen_rehearsal(args.database, args.id)
        else:
            view = answer_rehearsal(args.database, args.id, seat=args.seat,
                                    ticket=args.ticket, option=getattr(args, "option", None))
    except (ProcedureError, OSError, sqlite3.Error, ValueError, KeyError, TypeError) as exc:
        parser.error(str(exc))
    print(json.dumps(view, indent=2))


if __name__ == "__main__":
    main()
