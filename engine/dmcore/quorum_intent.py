"""Parse clear Quorum protocol intent from player text.

The small routed decider is taught Lattice/dicebound shapes by default and often
emits ``{"actions": []}`` for Signal Accord. Mirror look/move injection: when the
player's words clearly name a protocol move, build the engine action here so the
table cannot stall on an empty model reply.
"""
from __future__ import annotations

import re
from typing import Any


_PROPOSE_RE = re.compile(
    # Advisory "what should I commit" must NOT match — require an actual propose verb
    # or explicit warrant/frame commit phrasing.
    r"\b(propose|i (?:will |wanna |want to )?propose|"
    r"put (?:this|that|a warrant) on the frame|"
    r"(?:add|set|write) (?:a )?warrant|"
    r"warrant:)\b",
    re.I,
)
_SEAL_RE = re.compile(r"\bseal(?:s|ed|ing)?\b", re.I)
_PASS_RE = re.compile(r"\bpass(?:es|ed|ing)?\b|\bhold(?:s|ing)?\b|\bskip(?:s|ped|ping)?\b", re.I)
_RETRIEVE_RE = re.compile(r"\bretrieve|\bpull (?:from )?(?:the )?cache|\bscavenge|\bsearch (?:the )?scrap\b", re.I)
_CHALLENGE_RE = re.compile(r"\bchallenge|\bcontest|\bstrike (?:the )?warrant\b", re.I)
_CITE_RE = re.compile(r"\bcite|\bground (?:it|this|that)\b", re.I)


def _ledger_ids(engine) -> list[str]:
    try:
        snap = engine.quorum_snapshot()
    except Exception:
        return []
    out = []
    for f in snap.get("ledger") or []:
        if isinstance(f, dict) and f.get("id"):
            out.append(str(f["id"]))
    return out


def _frame_ids(engine) -> list[str]:
    try:
        snap = engine.quorum_snapshot()
    except Exception:
        return []
    return [str(w.get("id")) for w in (snap.get("frame") or []) if isinstance(w, dict) and w.get("id")]


def _named_ids(text: str, ids: list[str]) -> list[str]:
    matches = []
    for item in ids:
        match = re.search(rf"(?<![\w-]){re.escape(item)}(?![\w-])", text, re.I)
        if match:
            matches.append((match.start(), item))
    return [item for _, item in sorted(matches)]


def _propose_text(player_text: str) -> str:
    text = (player_text or "").strip()
    # Strip leading verb fluff: "Propose a warrant: Carrier…" / "I propose that…"
    text = re.sub(
        r"^(?:i\s+)?(?:propose|commit|warrant)(?:\s+a\s+warrant)?(?:\s+citing[^.:,]+)?[:\s-]*",
        "",
        text,
        flags=re.I,
    ).strip()
    text = re.sub(r"\bciting\b.*$", "", text, flags=re.I).strip(" :,-")
    return (text or player_text or "A grounded warrant").strip()[:500]


def _move_id(engine, op: str, fallback: str) -> str:
    try:
        return next(move for move, bound in engine.quorum_move_ops().items() if bound == op)
    except (AttributeError, StopIteration):
        return fallback


def quorum_actions_from_text(player_text: str, engine, actor: str) -> list[dict[str, Any]]:
    """Return 0–1 Quorum action specs inferred from ``player_text``."""
    if not engine.supports_quorum:
        return []
    raw = (player_text or "").strip()
    if not raw:
        return []
    low = raw.lower()
    actor = str(actor or "pc")
    insert = _move_id(engine, "insert_warrant", "propose")
    challenge = _move_id(engine, "open_challenge", "challenge")
    cite = _move_id(engine, "add_cites", "cite")
    retrieve = _move_id(engine, "reveal_fact", "retrieve")
    seal = _move_id(engine, "seal_frame", "seal")
    wait = _move_id(engine, "wait", "pass")

    # Order matters: seal/pass/retrieve/challenge before the broader propose.
    if _SEAL_RE.search(raw) and not _PROPOSE_RE.search(raw):
        return [{"type": seal, "actor": actor}]
    if _PASS_RE.search(raw) and _pass_ok(low):
        return [{"type": wait, "actor": actor}]
    if _RETRIEVE_RE.search(raw):
        return [{"type": retrieve, "actor": actor}]
    if _CHALLENGE_RE.search(raw):
        ids = _frame_ids(engine)
        named = _named_ids(raw, ids)
        wid = named[0] if named else ids[0] if len(ids) == 1 else None
        if wid:
            return [{"type": challenge, "actor": actor, "warrant": wid}]
        return []
    if _CITE_RE.search(raw) and not _PROPOSE_RE.search(raw):
        cites = _named_ids(raw, _ledger_ids(engine))
        ids = _frame_ids(engine)
        named = _named_ids(raw, ids)
        wid = named[0] if named else ids[-1] if ids else None
        if wid and cites:
            return [{"type": cite, "actor": actor, "warrant": wid, "cites": cites}]
        return []
    if _PROPOSE_RE.search(raw):
        ledger = _ledger_ids(engine)
        cites = _named_ids(raw, ledger)
        if not cites:
            # Default: ground on every seed cite the seat already knows.
            cites = [i for i in ledger if i.startswith("seed-")][:2]
        if not cites and re.search(r"\bledger\b", low):
            cites = ledger[:2]
        gap = bool(re.search(r"\bgap\b", low)) and not cites
        if not cites and not gap:
            return []
        return [{
            "type": insert,
            "actor": actor,
            "text": _propose_text(raw),
            "cites": cites,
            "gap": gap,
        }]
    return []


def _pass_ok(low: str) -> bool:
    """True when pass/hold/skip is the move, not propose/seal wording."""
    if re.search(r"\bpropose\b|\bwarrant\b|\bseal\b|\bretrieve\b|\bchallenge\b|\bcite\b", low):
        return False
    return bool(re.search(r"\bpass\b|\bhold\b|\bskip\b", low))
