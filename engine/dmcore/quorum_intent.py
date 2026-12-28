"""Parse clear Quorum protocol intent from player text.

The small routed decider is taught Lattice/dicebound shapes by default and often
emits ``{"actions": []}`` for Signal Accord. Mirror look/move injection: when the
player's words clearly name a protocol move, build the engine action here so the
table cannot stall on an empty model reply.
"""
from __future__ import annotations

import re
from typing import Any


# A line plays a move only when the move is what it opens with. Talk that merely
# contains "hold", "skip", "challenge" or "amend" stays talk.
_COMMAND_RE = re.compile(r"^\s*@", re.M)
_LEAD_RE = re.compile(
    r"^(?:(?:i|we)(?:['\u2019]ll|['\u2019]d like to| will| want to| wanna| would like to)?\s+"
    r"|let me\s+|let['\u2019]?s\s+)?",
    re.I,
)
_SHIPPED_VERBS = {
    "propose": r"propose|(?:add|set|write) (?:a )?(?=warrant\b)|(?=warrant\s*:)"
               r"|put (?:this|that|a warrant) on the frame",
    "seal": r"seal",
    "pass": r"pass|hold|skip",
    "retrieve": r"retrieve|scavenge|pull(?= (?:from )?(?:the )?cache\b)"
                r"|search(?= (?:the )?(?:scrap|cache)\b)",
    "challenge": r"challenge|contest|strike(?= (?:the )?warrant\b)",
    "cite": r"cite|ground(?= (?:it|this|that)\b)",
    "revise": r"revise|amend|rewrite",
}
_SHAPES = {
    "wait": re.compile(
        r"(?:(?:for |on )?(?:this|my|the|a) (?:turn|round|tick|pulse|beat|go|move|action)"
        r"|here|for now|now)?", re.I),
    "seal_frame": re.compile(r"(?:(?:the|this|our) frame|frame|it|this|that)?(?: now)?", re.I),
    "reveal_fact": re.compile(
        r"|.*\b(?:cache|scrap|ledger|facts?|evidence|archive|records?|logs?)\b.*|now", re.I),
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


def _opening_move(raw: str, bindings: list[tuple[str, str]]) -> tuple[str, str, str] | None:
    """The move a line opens with, as its id, its op, and the words after the verb."""
    line = raw[_LEAD_RE.match(raw).end():]
    for move, op in bindings:
        for verb in (re.escape(move), _SHIPPED_VERBS.get(move)):
            match = verb and re.match(rf"(?:{verb})(?![\w-])", line, re.I)
            if match:
                return move, op, line[match.end():].strip()
    return None


def _plays(op: str, rest: str, raw: str, engine) -> bool:
    """Whether the words after the verb are about the protocol at all."""
    shape = _SHAPES.get(op)
    if shape is not None:
        return shape.fullmatch(rest.rstrip(" .!")) is not None and not rest.endswith("?")
    if op == "insert_warrant":
        return bool(re.search(r"\bwarrant\b|\bciting\b|\bgap\b|^:", rest, re.I)
                    or re.search(r"\bon the frame\b", raw, re.I)
                    or _named_ids(rest, _ledger_ids(engine)))
    if op == "add_cites":
        return bool(_named_ids(rest, _ledger_ids(engine)))
    return bool(re.search(r"\bwarrant\b", rest, re.I) or _named_ids(rest, _frame_ids(engine)))


def _revised_text(rest: str, wid: str) -> str:
    """The new claim in "revise warrant w_1: Carrier holds", without its address."""
    text = re.sub(r"^(?:(?:the|a|my|our|this|that)\s+)?warrant\b", "", rest, flags=re.I).strip()
    text = re.sub(rf"^{re.escape(wid)}(?![\w-])", "", text, flags=re.I).strip()
    text = re.sub(r"^citing\b[^:]*", "", text, flags=re.I)
    text = re.sub(r"^\s*(?:on the frame\b)?\s*(?:to (?:say|read)\b|to\b)?[\s:,\u2013\u2014-]*", "", text,
                  flags=re.I)
    return text.strip()


def _action_for(move: str, op: str, rest: str, raw: str, engine, actor: str) -> list[dict[str, Any]]:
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
        if not wid:
            return []
        text = _revised_text(rest, wid)
        if not text:
            return []
        if text.lower().rstrip(".!") == "strike":
            return [{"type": move, "actor": actor, "warrant": wid, "strike": True}]
        action = {"type": move, "actor": actor, "warrant": wid, "text": text}
        address = re.match(r"[^:]*\bciting\b[^:]*:", rest, re.I)
        cites = _named_ids(address.group(0), _ledger_ids(engine)) if address else []
        if cites:
            action["cites"] = cites
        return [action]
    if op == "insert_warrant":
        ledger = _ledger_ids(engine)
        cites = _named_ids(raw, ledger)
        gap = bool(re.search(r"\bgap\b", low)) and not cites
        warrant = _propose_text(raw, move)
        if not warrant:
            return []
        return [{
            "type": move,
            "actor": actor,
            "text": warrant,
            "cites": cites,
            "gap": gap,
        }]
    return []


def _chosen_move(player_text: str, engine) -> tuple[str, str, str] | None:
    raw = (player_text or "").strip()
    if not engine.supports_quorum or not raw or _COMMAND_RE.search(raw):
        return None
    chosen = _opening_move(raw, _bindings(engine))
    if chosen is None or not _plays(chosen[1], chosen[2], raw, engine):
        return None
    return chosen


def quorum_line_names_move(player_text: str, engine) -> bool:
    """True when the line plays a protocol move, even if the warrant is unfinished."""
    return bool(quorum_actions_from_text(player_text, engine, "pc")
                or quorum_insert_needs_text(player_text, engine))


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
    return _action_for(*chosen, raw, engine, str(actor or "pc"))
