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
_REVISE_RE = re.compile(r"\brevise|\bamend|\brewrite\b", re.I)
_SHIPPED_VERBS = {
    "propose": _PROPOSE_RE,
    "seal": _SEAL_RE,
    "pass": _PASS_RE,
    "retrieve": _RETRIEVE_RE,
    "challenge": _CHALLENGE_RE,
    "cite": _CITE_RE,
    "revise": _REVISE_RE,
}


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


_CHIP_STUB_RE = re.compile(
    r"^(?:on the frame(?: with cites from the ledger)?|"
    r"with cites from the ledger|"
    r"citing the ledger)$",
    re.I,
)


def _propose_text(player_text: str, move_id: str = "propose") -> str:
    text = (player_text or "").strip()
    # Strip leading verb fluff: "Propose a warrant: Carrier…" / "I propose that…"
    verbs = "|".join(re.escape(word) for word in {move_id, "propose", "commit", "warrant"} if word)
    text = re.sub(
        rf"^(?:i\s+)?(?:{verbs})(?:\s+a\s+warrant)?(?:\s+citing[^.:,]+)?[:\s-]*",
        "",
        text,
        flags=re.I,
    ).strip()
    text = re.sub(r"\bciting\b.*$", "", text, flags=re.I).strip(" :,-")
    if not text or _CHIP_STUB_RE.match(text):
        return ""
    return text[:500]


def _bindings(engine) -> list[tuple[str, str]]:
    try:
        return list(engine.quorum_move_ops().items())
    except AttributeError:
        return [
            ("cite", "add_cites"),
            ("challenge", "open_challenge"),
            ("revise", "amend_warrant"),
            ("propose", "insert_warrant"),
            ("retrieve", "reveal_fact"),
            ("seal", "seal_frame"),
            ("pass", "wait"),
        ]


def _named_move(raw: str, bindings: list[tuple[str, str]]) -> tuple[str, str] | None:
    named = _named_ids(raw, [move for move, _ in bindings])
    if not named:
        return None
    move = named[0]
    op = next(bound for name, bound in bindings if name == move)
    return move, op


def _shipped_move(raw: str, low: str, bindings: list[tuple[str, str]]) -> tuple[str, str] | None:
    present = {move: op for move, op in bindings}
    order = ("seal", "pass", "retrieve", "challenge", "cite", "revise", "propose")
    for move in order:
        if move not in present:
            continue
        pattern = _SHIPPED_VERBS[move]
        if move == "seal" and pattern.search(raw) and not _PROPOSE_RE.search(raw):
            return move, present[move]
        if move == "pass" and pattern.search(raw) and _pass_ok(low, present):
            return move, present[move]
        if move == "cite" and pattern.search(raw) and not _PROPOSE_RE.search(raw):
            return move, present[move]
        if move == "revise" and pattern.search(raw) and not _PROPOSE_RE.search(raw):
            return move, present[move]
        if move in ("retrieve", "challenge", "propose") and pattern.search(raw):
            return move, present[move]
    return None


def _action_for(move: str, op: str, raw: str, engine, actor: str) -> list[dict[str, Any]]:
    low = raw.lower()
    if op == "seal_frame":
        return [{"type": move, "actor": actor}]
    if op == "wait":
        return [{"type": move, "actor": actor}]
    if op == "reveal_fact":
        return [{"type": move, "actor": actor}]
    if op == "open_challenge":
        ids = _frame_ids(engine)
        named = _named_ids(raw, ids)
        wid = named[0] if named else ids[0] if len(ids) == 1 else None
        if wid:
            return [{"type": move, "actor": actor, "warrant": wid}]
        return []
    if op == "add_cites":
        cites = _named_ids(raw, _ledger_ids(engine))
        ids = _frame_ids(engine)
        named = _named_ids(raw, ids)
        wid = named[0] if named else ids[-1] if ids else None
        if wid and cites:
            return [{"type": move, "actor": actor, "warrant": wid, "cites": cites}]
        return []
    if op == "amend_warrant":
        ids = _frame_ids(engine)
        named = _named_ids(raw, ids)
        wid = named[0] if named else ids[-1] if ids else None
        if wid:
            return [{"type": move, "actor": actor, "warrant": wid, "text": raw}]
        return []
    if op == "insert_warrant":
        ledger = _ledger_ids(engine)
        cites = _named_ids(raw, ledger)
        if not cites:
            cites = [i for i in ledger if i.startswith("seed-")][:2]
        if not cites and re.search(r"\bledger\b", low):
            cites = ledger[:2]
        gap = bool(re.search(r"\bgap\b", low)) and not cites
        warrant = _propose_text(raw, move)
        if not warrant:
            return []
        if not cites and not gap:
            return []
        return [{
            "type": move,
            "actor": actor,
            "text": warrant,
            "cites": cites,
            "gap": gap,
        }]
    return []


def _chosen_move(player_text: str, engine) -> tuple[str, str] | None:
    if not engine.supports_quorum:
        return None
    raw = (player_text or "").strip()
    if not raw:
        return None
    bindings = _bindings(engine)
    return _named_move(raw, bindings) or _shipped_move(raw, raw.lower(), bindings)


def quorum_line_names_move(player_text: str, engine) -> bool:
    """True when the line names a protocol move, even if the warrant is unfinished."""
    return _chosen_move(player_text, engine) is not None


def quorum_insert_needs_text(player_text: str, engine) -> bool:
    """True when the line tries to insert a warrant but wrote no claim."""
    chosen = _chosen_move(player_text, engine)
    if not chosen or chosen[1] != "insert_warrant":
        return False
    return not _propose_text(player_text, chosen[0])


def quorum_actions_from_text(player_text: str, engine, actor: str) -> list[dict[str, Any]]:
    """Return 0–1 Quorum action specs inferred from ``player_text``."""
    chosen = _chosen_move(player_text, engine)
    if not chosen:
        return []
    raw = (player_text or "").strip()
    actor = str(actor or "pc")
    return _action_for(chosen[0], chosen[1], raw, engine, actor)


def _pass_ok(low: str, present: dict[str, str] | None = None) -> bool:
    """True when pass/hold/skip is the move, not another named protocol verb."""
    words = ["warrant"]
    if present:
        words.extend(present)
    else:
        words.extend(("propose", "seal", "retrieve", "challenge", "cite", "revise"))
    if re.search(r"\b(?:" + "|".join(re.escape(word) for word in words) + r")\b", low):
        return False
    return bool(re.search(r"\bpass\b|\bhold\b|\bskip\b", low))
