"""Quorum: protocol-first shared-truth locking (AI-native family).

Not Fate. Agents commit typed moves against a shared Frame and a citable Ledger.
Dice appear only on Retrieve (d6 vs opacity). Win and lose are engine predicates.

Party YAML keys: ``role`` (composer | critic | scout), ``attention`` (int),
``refresh_attention`` (int, optional; defaults to attention), optional ``stance``
(list of tags). Scenario ``raw.quorum`` may set ``ticks``, ``max_drift``,
``opacity``, and ``cache`` (list of {id, text} facts for Retrieve).

Moves: propose, challenge, cite, revise, retrieve, seal, pass.
A protocol may rename those ids when every move also names its Frame ``op``.
``validate_protocol`` compiles a ``kernels.protocol`` object for the pure
helpers below. Campaign callers that omit it continue to use built-in rules.
"""
from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from types import MappingProxyType
from typing import Any, Iterable, Literal, Sequence

from .common import Outcome

ROLES = frozenset({"composer", "critic", "scout"})
PROTOCOL_ID = "quorum_v1"
_MOVE_IDS = frozenset({"cite", "challenge", "revise", "propose", "retrieve", "seal", "pass"})
# These are the only moves with a per-seat, per-Pulse discount counter.
_DISCOUNT_MOVES = frozenset({"challenge", "propose"})
# Frame operations a protocol move may bind. The move id is a label; the op decides.
FRAME_OPS = frozenset({
    "insert_warrant", "open_challenge", "add_cites", "amend_warrant",
    "reveal_fact", "seal_frame", "wait",
})
_DISCOUNT_OPS = frozenset({"insert_warrant", "open_challenge"})
_MOVE_KEY = re.compile(r"^[a-z][a-z0-9_]{0,63}$")

DEFAULT_TICKS = 6
DEFAULT_OPACITY = 4
DEFAULT_ATTENTION = 3


@dataclass(frozen=True)
class _MoveConfig:
    attention: int
    discounts: tuple[tuple[str, int], ...]


@dataclass(frozen=True)
class ProtocolConfig:
    moves: tuple[tuple[str, _MoveConfig], ...]
    min_seals: int | Literal["all"]
    max_open_challenges: int | None
    ticks_lte: int
    drift_gte: int


def default_protocol() -> dict[str, Any]:
    """Return a fresh JSON-compatible ``kernels.protocol`` for built-in Quorum."""
    return {
        "id": PROTOCOL_ID,
        "moves": [
            {"id": "cite", "cost": {"Attention": 0}},
            {"id": "challenge", "cost": {"Attention": 1}, "discounts": {"critic": 1}},
            {"id": "revise", "cost": {"Attention": 0}},
            {"id": "propose", "cost": {"Attention": 1}, "discounts": {"composer": 1}},
            {"id": "retrieve", "cost": {"Attention": 1}},
            {"id": "seal", "cost": {"Attention": 0}},
            {"id": "pass", "cost": {"Attention": 0}},
        ],
        # A pending challenge does not inherently prevent a lock.
        "win": {"min_seals": "all", "max_open_challenges": None},
        "lose": {"ticks_lte": 0, "drift_gte": 3},
    }


def _fields(value: Any, path: str, required: set[str], *,
            optional: tuple[str, ...] = ()) -> dict:
    if not isinstance(value, dict):
        raise ValueError(f"{path} must be an object")
    missing = required - value.keys()
    extra = value.keys() - required - set(optional)
    if missing:
        raise ValueError(f"{path} is missing {', '.join(sorted(missing))}")
    if extra:
        raise ValueError(f"{path} has unknown fields: {', '.join(sorted(map(str, extra)))}")
    return value


def _integer(value: Any, path: str, minimum: int) -> int:
    if type(value) is not int or value < minimum:
        raise ValueError(f"{path} must be an integer >= {minimum}")
    return value


def validate_protocol(value: Any) -> ProtocolConfig:
    """Validate a full protocol object and compile it for the Quorum helpers.

    The native move handlers and state layout are fixed. A new protocol names
    each Frame ``op``, so the move id is a label. A legacy protocol without
    ``op`` keeps the seven shipped ids. When any move names ``op``, every move
    must bind a unique key to one Frame operation. List order is priority.
    Discounts subtract Attention once per Pulse for the configured roles on
    the insert and challenge operations. Seal thresholds always count party
    seats sealed against the current grounded Frame.
    """
    path = "kernels.protocol"
    spec = _fields(value, path, {"id", "moves", "win", "lose"})
    if spec["id"] != PROTOCOL_ID:
        raise ValueError(f"{path}.id must be {PROTOCOL_ID}")
    if not isinstance(spec["moves"], list):
        raise ValueError(f"{path}.moves must be a list")
    moves = {}
    for i, item in enumerate(spec["moves"]):
        row_path = f"{path}.moves[{i}]"
        row = _fields(item, row_path, {"id", "cost"}, optional=("discounts", "op"))
        move = row["id"]
        authored = "op" in row
        if authored:
            if not isinstance(move, str) or not _MOVE_KEY.fullmatch(move) or move in moves:
                raise ValueError(f"{row_path}.id must be a unique move key")
            if row["op"] not in FRAME_OPS:
                raise ValueError(f"{row_path}.op must be a Frame operation")
        elif not isinstance(move, str) or move not in _MOVE_IDS or move in moves:
            raise ValueError(f"{row_path}.id must be a known, unique Quorum move")
        cost_path = f"{row_path}.cost"
        cost = _fields(row["cost"], cost_path, {"Attention"})
        attention = _integer(cost["Attention"], f"{cost_path}.Attention", 0)
        discounts = []
        if "discounts" in row:
            discount_path = f"{row_path}.discounts"
            discount_ok = row["op"] in _DISCOUNT_OPS if authored else move in _DISCOUNT_MOVES
            if not discount_ok:
                raise ValueError(f"{discount_path} is only supported for Challenge or Propose")
            for role, raw_amount in _fields(row["discounts"], discount_path, set(),
                                            optional=tuple(ROLES)).items():
                amount = _integer(raw_amount, f"{discount_path}.{role}", 0)
                if amount > attention:
                    raise ValueError(f"{discount_path}.{role} must not exceed the move cost")
                discounts.append((role, amount))
        moves[move] = _MoveConfig(attention, tuple(discounts))
    authored_ops = [item.get("op") for item in spec["moves"] if isinstance(item, dict) and "op" in item]
    if authored_ops:
        if len(authored_ops) != len(spec["moves"]):
            raise ValueError(f"{path}.moves must bind an operation on every move")
        if set(authored_ops) != FRAME_OPS or len(authored_ops) != len(FRAME_OPS):
            raise ValueError(f"{path}.moves must bind each Frame operation once")
    elif moves.keys() != _MOVE_IDS:
        missing = ", ".join(sorted(_MOVE_IDS - moves.keys()))
        raise ValueError(f"{path}.moves is missing: {missing}")

    win = _fields(spec["win"], f"{path}.win", {"min_seals", "max_open_challenges"})
    min_seals = win["min_seals"]
    if min_seals != "all":
        min_seals = _integer(min_seals, f"{path}.win.min_seals", 1)
    max_open = win["max_open_challenges"]
    if max_open is not None:
        max_open = _integer(max_open, f"{path}.win.max_open_challenges", 0)
    lose = _fields(spec["lose"], f"{path}.lose", {"ticks_lte", "drift_gte"})
    return ProtocolConfig(
        moves=tuple(moves.items()),
        min_seals=min_seals,
        max_open_challenges=max_open,
        ticks_lte=_integer(lose["ticks_lte"], f"{path}.lose.ticks_lte", 0),
        drift_gte=_integer(lose["drift_gte"], f"{path}.lose.drift_gte", 1),
    )


DEFAULT_PROTOCOL = validate_protocol(default_protocol())
MOVES = tuple(move for move, _ in DEFAULT_PROTOCOL.moves)
MOVE_ORDER = MappingProxyType({name: i for i, name in enumerate(MOVES)})
DEFAULT_MAX_DRIFT = DEFAULT_PROTOCOL.drift_gte


def protocol_vocabulary() -> dict:
    return {
        "moves": list(MOVES),
        "resource": "Attention",
        "roles": sorted(ROLES),
        "discount_moves": sorted(_DISCOUNT_MOVES),
        "win": ["min_seals", "max_open_challenges"],
        "lose": ["ticks_lte", "drift_gte"],
    }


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


def empty_state(*, ticks: int = DEFAULT_TICKS, max_drift: int | None = None,
                opacity: int = DEFAULT_OPACITY,
                ledger: Iterable[dict] | None = None,
                cache: Iterable[dict] | None = None,
                protocol: ProtocolConfig = DEFAULT_PROTOCOL) -> dict[str, Any]:
    """Initial campaign blob; an explicit scenario max_drift overrides the protocol."""
    return {
        "ticks": max(0, int(ticks)),
        "max_drift": protocol.drift_gte if max_drift is None else max(1, int(max_drift)),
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


def win_predicate(state: dict, party_ids: Sequence[str], *,
                  protocol: ProtocolConfig = DEFAULT_PROTOCOL) -> bool:
    if not state or state.get("locked") or state.get("failed"):
        return False
    if int(state.get("ticks") or 0) <= protocol.ticks_lte:
        return False
    if int(state.get("drift") or 0) >= int(state.get("max_drift") or protocol.drift_gte):
        return False
    frame = state.get("frame") or []
    if not frame_valid(frame):
        return False
    max_open = protocol.max_open_challenges
    if max_open is not None and len(state.get("challenges") or []) > max_open:
        return False
    digest = frame_digest(frame)
    seals = state.get("seals") or {}
    if protocol.min_seals == "all":
        return consensus_sealed(seals, party_ids, digest)
    return sum(str(seals.get(pid) or "") == digest for pid in set(party_ids)) >= protocol.min_seals


def lose_reason(state: dict, *, protocol: ProtocolConfig = DEFAULT_PROTOCOL) -> str:
    """Empty string if still playable; otherwise why the cell failed."""
    if not state:
        return "no quorum state"
    if state.get("locked"):
        return ""
    if state.get("failed"):
        return str(state.get("fail_reason") or "failed")
    if int(state.get("drift") or 0) >= int(state.get("max_drift") or protocol.drift_gte):
        return "drift"
    if int(state.get("ticks") or 0) <= protocol.ticks_lte:
        return "ticks"
    return ""


def sort_moves(specs: Sequence[dict], *, protocol: ProtocolConfig = DEFAULT_PROTOCOL) -> list[dict]:
    """Stable sort by protocol move priority, with unknown moves last."""
    order = MOVE_ORDER if protocol is DEFAULT_PROTOCOL else {
        name: i for i, (name, _) in enumerate(protocol.moves)
    }
    indexed = list(enumerate(specs or []))
    indexed.sort(key=lambda pair: (
        order.get(str(pair[1].get("type") or "").lower(), len(order)),
        pair[0],
    ))
    return [spec for _, spec in indexed]


def attention_cost(role: str, move: str, *, used_free_challenge: bool = False,
                   used_free_propose: bool = True,
                   protocol: ProtocolConfig = DEFAULT_PROTOCOL) -> int:
    """Attention to spend for this move given role discounts."""
    role = normalize_role(role)
    move = str(move or "").lower()
    config = dict(protocol.moves).get(move)
    if config is None:
        return 0
    used = used_free_challenge if move == "challenge" else used_free_propose
    discount = 0 if used else attention_discount(role, move, protocol=protocol)
    return config.attention - discount


def attention_discount(role: str, move: str, *, protocol: ProtocolConfig = DEFAULT_PROTOCOL) -> int:
    config = dict(protocol.moves).get(move)
    return dict(config.discounts).get(normalize_role(role), 0) if config else 0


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


def _desk_count_phrase(n: int, singular: str, plural: str) -> str:
    return f"{n} {singular if n == 1 else plural}"


def desk_find_cues(
    frame: Sequence[dict] | None,
    ledger: Sequence[dict] | None,
) -> dict[str, Any]:
    """RHSP mid-pulse find contract for seated desks (roadmap U3).

    Labels match Quorum rails: Play → Frame, Pack → Ledger. Clients can render
    summaries and warrant/fact lines without facilitator chrome.
    """
    frame_rows = [w for w in (frame or []) if isinstance(w, dict)]
    ledger_rows = [f for f in (ledger or []) if isinstance(f, dict)]
    frame_n = len(frame_rows)
    ledger_n = len(ledger_rows)
    frame_lines = []
    for w in frame_rows:
        text = str(w.get("text") or "").strip() or str(w.get("id") or "").strip()
        if text:
            frame_lines.append(text)
    ledger_lines = []
    for f in ledger_rows:
        text = str(f.get("text") or "").strip()
        fid = str(f.get("id") or "").strip()
        if text and fid:
            ledger_lines.append(f"{fid}: {text}")
        elif text or fid:
            ledger_lines.append(text or fid)
    return {
        "frame_label": "Frame",
        "ledger_label": "Ledger",
        "play_rail": "Frame",
        "pack_rail": "Ledger",
        "frame_count": frame_n,
        "ledger_count": ledger_n,
        "frame_summary": f"Frame: {_desk_count_phrase(frame_n, 'warrant', 'warrants')}",
        "ledger_summary": f"Ledger: {_desk_count_phrase(ledger_n, 'fact', 'facts')}",
        "frame_lines": frame_lines,
        "ledger_lines": ledger_lines,
        "visible": bool(frame_n or ledger_n),
    }
