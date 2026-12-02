"""Quorum: protocol-first shared-truth locking (AI-native family).

Not Fate. Agents commit typed moves against a shared Frame and a citable Ledger.
Dice appear only on Retrieve (d6 vs opacity). Win and lose are engine predicates.

Party YAML keys: ``role`` (composer | critic | scout), ``attention`` (int),
``refresh_attention`` (int, optional; defaults to attention), optional ``stance``
(list of tags). Scenario ``raw.quorum`` may set ``ticks``, ``max_drift``,
``opacity``, and ``cache`` (list of {id, text} facts for Retrieve).

Moves: propose, challenge, cite, revise, retrieve, seal, pass.
"""
from __future__ import annotations

import hashlib
import json
from typing import Any, Iterable, Sequence

from .common import Outcome

ROLES = frozenset({"composer", "critic", "scout"})
MOVES = ("cite", "challenge", "revise", "propose", "retrieve", "seal", "pass")
MOVE_ORDER = {name: i for i, name in enumerate(MOVES)}

DEFAULT_TICKS = 6
DEFAULT_MAX_DRIFT = 3
DEFAULT_OPACITY = 4
DEFAULT_ATTENTION = 3


def normalize_role(role: str | None) -> str:
    key = str(role or "composer").strip().lower()
    return key if key in ROLES else "composer"


def warrant_grounded(warrant: dict) -> bool:
    """True when the warrant cites at least one ledger id or is an honest Gap."""
    if bool(warrant.get("gap")):
        return True
    cites = warrant.get("cites") or []
    return isinstance(cites, list) and any(str(c).strip() for c in cites)


def frame_digest(frame: Sequence[dict] | None) -> str:
    """Stable short hash of the Frame contents (order + text + cites + gap)."""
    rows = []
    for w in frame or []:
        if not isinstance(w, dict):
            continue
        cites = sorted(str(c).strip() for c in (w.get("cites") or []) if str(c).strip())
        rows.append({
            "id": str(w.get("id") or "").strip(),
            "text": str(w.get("text") or "").strip(),
            "cites": cites,
            "gap": bool(w.get("gap")),
        })
    payload = json.dumps(rows, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()[:12]


def empty_state(*, ticks: int = DEFAULT_TICKS, max_drift: int = DEFAULT_MAX_DRIFT,
                opacity: int = DEFAULT_OPACITY,
                ledger: Iterable[dict] | None = None,
                cache: Iterable[dict] | None = None) -> dict[str, Any]:
    """Initial Quorum campaign blob stored on the ``__quorum__`` meta entity."""
    return {
        "ticks": max(0, int(ticks)),
        "max_drift": max(1, int(max_drift)),
        "opacity": max(1, int(opacity)),
        "drift": 0,
        "frame": [],
        "ledger": [_norm_fact(f) for f in (ledger or []) if _norm_fact(f)],
        "cache": [_norm_fact(f) for f in (cache or []) if _norm_fact(f)],
        "seals": {},
        "challenges": [],
        "acted_this_pulse": [],
        "pulse": 1,
        "locked": False,
        "failed": False,
        "fail_reason": "",
    }


def _norm_fact(raw: dict | str) -> dict | None:
    if isinstance(raw, str):
        text = raw.strip()
        if not text:
            return None
        return {"id": hashlib.sha256(text.encode()).hexdigest()[:10], "text": text, "source": "seed"}
    if not isinstance(raw, dict):
        return None
    text = str(raw.get("text") or "").strip()
    if not text:
        return None
    fid = str(raw.get("id") or "").strip() or hashlib.sha256(text.encode()).hexdigest()[:10]
    return {
        "id": fid,
        "text": text,
        "source": str(raw.get("source") or "seed").strip() or "seed",
    }


def retrieve(die: int, opacity: int, *, bonus: int = 0) -> Outcome:
    """d6 + bonus vs opacity. Success pulls one cache fact into the Ledger."""
    face = max(1, min(6, int(die)))
    opacity = max(1, int(opacity))
    bonus = int(bonus)
    total = face + bonus
    success = total >= opacity
    margin = total - opacity
    level = "success" if success else "fail"
    if success and margin >= 3:
        level = "style"
    return Outcome(
        success=success,
        natural=face,
        total=total,
        modifier=bonus,
        difficulty=opacity,
        level=level,
        margin=margin,
        detail={"die": face, "opacity": opacity, "bonus": bonus, "move": "retrieve"},
    )


def frame_valid(frame: Sequence[dict] | None) -> bool:
    rows = [w for w in (frame or []) if isinstance(w, dict)]
    if not rows:
        return False
    return all(warrant_grounded(w) for w in rows)


def consensus_sealed(seals: dict | None, party_ids: Sequence[str], digest: str) -> bool:
    """True when every party seat sealed the same non-empty digest."""
    if not digest or not party_ids:
        return False
    seals = seals or {}
    for pid in party_ids:
        if str(seals.get(pid) or "") != digest:
            return False
    return True


def win_predicate(state: dict, party_ids: Sequence[str]) -> bool:
    if not state or state.get("locked") or state.get("failed"):
        return False
    if int(state.get("ticks") or 0) <= 0:
        return False
    if int(state.get("drift") or 0) >= int(state.get("max_drift") or DEFAULT_MAX_DRIFT):
        return False
    frame = state.get("frame") or []
    if not frame_valid(frame):
        return False
    digest = frame_digest(frame)
    return consensus_sealed(state.get("seals"), party_ids, digest)


def lose_reason(state: dict) -> str:
    """Empty string if still playable; otherwise why the cell failed."""
    if not state:
        return "no quorum state"
    if state.get("locked"):
        return ""
    if state.get("failed"):
        return str(state.get("fail_reason") or "failed")
    if int(state.get("drift") or 0) >= int(state.get("max_drift") or DEFAULT_MAX_DRIFT):
        return "drift"
    if int(state.get("ticks") or 0) <= 0:
        return "ticks"
    return ""


def sort_moves(specs: Sequence[dict]) -> list[dict]:
    """Stable sort by MOVE_ORDER, then original index."""
    indexed = list(enumerate(specs or []))
    indexed.sort(key=lambda pair: (
        MOVE_ORDER.get(str(pair[1].get("type") or "").lower(), 99),
        pair[0],
    ))
    return [spec for _, spec in indexed]


def attention_cost(role: str, move: str, *, used_free_challenge: bool = False,
                   used_free_propose: bool = True) -> int:
    """Attention to spend for this move given role discounts."""
    role = normalize_role(role)
    move = str(move or "").lower()
    if move in ("pass", "cite", "revise", "seal"):
        return 0
    if move == "challenge":
        if role == "critic" and not used_free_challenge:
            return 0
        return 1
    if move == "propose":
        if role == "composer" and not used_free_propose:
            return 0
        return 1
    if move == "retrieve":
        return 1
    return 0


def retrieve_bonus(role: str) -> int:
    return 2 if normalize_role(role) == "scout" else 0


def recount_drift(frame: Sequence[dict] | None, *, peeked: bool = False) -> int:
    """Drift = ungrounded warrants + peek penalty."""
    drift = 0
    for w in frame or []:
        if isinstance(w, dict) and not warrant_grounded(w):
            drift += 1
    if peeked:
        drift += 2
    return drift
