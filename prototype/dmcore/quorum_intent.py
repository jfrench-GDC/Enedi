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
_LEDGER_ID_RE = re.compile(r"\b(seed-[a-z0-9-]+|tel-[a-z0-9-]+)\b", re.I)
_WARRANT_ID_RE = re.compile(r"\b(w_[a-z0-9]+)\b", re.I)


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


def quorum_actions_from_text(player_text: str, engine, actor: str) -> list[dict[str, Any]]:
    """Return 0–1 Quorum action specs inferred from ``player_text``."""
    from . import engines as _eng

    if _eng.family_for(engine.campaign.ruleset) != "quorum":
        return []
    raw = (player_text or "").strip()
    if not raw:
        return []
    low = raw.lower()
    actor = str(actor or "pc")

    # Order matters: seal/pass/retrieve/challenge before the broader propose.
    if _SEAL_RE.search(raw) and not _PROPOSE_RE.search(raw):
        return [{"type": "seal", "actor": actor}]
    if _PASS_RE.search(raw) and _pass_ok(low):
        return [{"type": "pass", "actor": actor}]
    if _RETRIEVE_RE.search(raw):
        return [{"type": "retrieve", "actor": actor}]
    if _CHALLENGE_RE.search(raw):
        wid = None
        m = _WARRANT_ID_RE.search(raw)
        if m:
            wid = m.group(1)
        else:
            ids = _frame_ids(engine)
            wid = ids[0] if len(ids) == 1 else None
        if wid:
            return [{"type": "challenge", "actor": actor, "warrant": wid}]
        return []
    if _CITE_RE.search(raw):
        cites = [m.group(1) for m in _LEDGER_ID_RE.finditer(raw)]
        ledger = set(_ledger_ids(engine))
        cites = [c for c in cites if c in ledger] or [c for c in cites]
        wid = None
        m = _WARRANT_ID_RE.search(raw)
        if m:
            wid = m.group(1)
        else:
            ids = _frame_ids(engine)
            wid = ids[-1] if ids else None
        if wid and cites:
            return [{"type": "cite", "actor": actor, "warrant": wid, "cites": cites}]
        return []
    if _PROPOSE_RE.search(raw):
        cites = [m.group(1) for m in _LEDGER_ID_RE.finditer(raw)]
        ledger = set(_ledger_ids(engine))
        cites = [c for c in cites if c in ledger]
        if not cites:
            # Default: ground on every seed cite the seat already knows.
            cites = [i for i in _ledger_ids(engine) if i.startswith("seed-")][:2]
        gap = bool(re.search(r"\bgap\b", low)) and not cites
        if not cites and not gap:
            return []
        return [{
            "type": "propose",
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
