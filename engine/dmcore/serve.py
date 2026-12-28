"""Solo phone + PC server (milestone M1).

The PC is the host: it runs the scenario, the authoritative engine, the SQLite
state, and the AI GM (local Ollama). The phone is a thin browser client on the
same Wi-Fi. **The engine boundary is unchanged** — the phone sends *proposed*
actions, the server routes them through the same ``Session``/``execute_action``
interpreter the CLI uses, and only the engine commits state. Before that
write, the server asks the Rust session host whether this connection is
attached to the saved campaign. A command with no session is refused and the
save is not written. A second connection reads that same save. An attached
procedure command is applied by that host.

    python3 -m dmcore.serve --scenario scenarios/nightmare_dicebound.yaml

The server prints a tokenised URL (``?k=...``). Open it on the phone; the token
is exchanged for an HttpOnly cookie. This is LAN-grade access control, not
internet-grade: bind to ``127.0.0.1`` if you do not want other devices to reach it.

Why stdlib: the engine's point is a thin, dependency-light core. The
server is threaded so each request runs in its own thread, and a single
re-entrant engine lock serialises state mutations so the engine graph is never
half-written by two actions at once. **Today the lock is held for the whole
``/api/turn`` path**, including the model call. State reads can use the last
committed view during that call. ``/api/turn-status`` reports whether work is
pending without taking the engine lock or reading campaign data.

Host vs player (multi-seat): opening ``/gm``, ``/edit``, ``/app``, or ``/rules``
sets an HttpOnly ``dm_gm`` cookie. Player faces (``/``, ``/play``, ``/join``)
clear it. Solo tables (one PC) treat the token holder as host. Player action
APIs require a claimed seat when the party has more than one PC. A claimed seat
always binds ``/api/act`` to that party id (client ``actor`` is ignored); only
unseated host/GM tooling may name another actor.

Role-scoped / WWW tables may also set a distinct ``guest_token`` (join QR). The
host credential alone may open GM faces and call table mutations; the guest
invite cannot. ``/api/state`` advertises a monotonic revision (``ETag`` /
``X-State-Revision``) so remote clients can poll with ``If-None-Match``.

NOTE: this supersedes the earlier "single-threaded HTTPServer ⇒ serialised, no
locks" design. That model made every fast action *feel* as slow as a GM turn —
the exact "floaty and disjointed" complaint the phone is meant to avoid.
"""
from __future__ import annotations

import argparse
import gzip
import json
import os
import re
import secrets
import socket
import sys
import threading
import time
import traceback
from contextlib import contextmanager
from copy import copy, deepcopy
from http.cookies import SimpleCookie
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlparse

from . import creation, environment, gm_desk, kernels, studio_web
from . import paths
from .audio import content_type, list_loops, resolve_loop, store_loop
from .author import (
    RevisionConflict,
    apply_scenario_ops,
    check_document,
    document_revision,
    read_document,
    save_document,
)
from .dice import Roller, attribute_points, validate_character_dice
from .engine import (Engine, EngineError, affordability_gaps, player_rejection,
                     validate_vitals, VITALS_PER_LEVEL, vitals_budget)
from .provider import (OllamaProvider, Provider, RoutedProvider, ScriptedProvider,
                       build_provider)
from .scenario import CREATION_KEYS, load_scenario
from .seats import CLAIM_COOKIE, SEAT_COOKIE, SeatRegistry, campaign_sidecar
from .procedures import ProcedureError
from .session import Session, execute_action, replay_seated
from .session_host import SessionHost, bind_engine_session
from . import table_host
from .state import StateStore
from .portraits import (
    content_type as portrait_content_type,
    list_portraits,
    public_url as portrait_public_url,
    resolve_portrait,
    store_portrait,
)
from .systems import (
    apply_ruleset_ops,
    delete_profile,
    profile_for,
    rulesets_payload,
    save_profile,
)
from .theater import as_gate_alias, from_incoming, theater_from_result
from .voice import MAX_AUDIO_BYTES, get_transcriber

WEB_DIR = Path(__file__).resolve().parent / "web"
# Same faces Studio embeds. Served so a phone can paint Enedi without a CDN.
FONT_DIR = Path(__file__).resolve().parents[2] / "studio" / "assets" / "fonts"
FONT_FILES = {"Fraunces.ttf": "font/ttf", "Outfit.ttf": "font/ttf"}
COOKIE = "dm_token"
GM_COOKIE = "dm_gm"
# The live table's own connection on the one saved campaign. A claimed seat is
# another connection on that same save. Neither id is taken from the command.
TABLE_CONNECTION = "table"
ATTRS = ("Brawn", "Finesse", "Vision", "Insight")
_request_ctx = threading.local()


def _knowledge_document(campaign, pc) -> dict:
    facts = [fact.to_dict() for fact in campaign.facts]
    objectives = []
    for name, meta in campaign.objectives.items():
        row = dict(meta) if isinstance(meta, dict) else {}
        row["name"] = name
        objectives.append(row)
    party = []
    for entity in campaign.entities.values():
        if getattr(entity, "kind", "") != "pc":
            continue
        party.append({
            "id": entity.id,
            "known_places": list(entity.data.get("known_places") or []),
        })
    if pc is not None and not any(row["id"] == pc.id for row in party):
        party.append({
            "id": pc.id,
            "known_places": list(pc.data.get("known_places") or []),
        })
    return {"facts": facts, "objectives": objectives, "party": party}


def _knowledge_view(campaign, pc, seat: str) -> dict:
    """Live player facts come from the Rust knowledge projection."""
    try:
        from enedi_core import knowledge_project
    except ImportError as exc:
        raise ProcedureError(
            "KNOWLEDGE_UNAVAILABLE: install the Rust core to project live facts"
        ) from exc
    who = pc.id if pc is not None else ""
    return json.loads(knowledge_project(
        json.dumps(_knowledge_document(campaign, pc), allow_nan=False),
        seat,
        who,
    ))


class NoSession(Exception):
    """The session host refused this command. The campaign save was not written."""

    def __init__(self, body: dict):
        self.body = {
            "ok": False,
            "applied": False,
            "code": str(body.get("code") or "NO_SESSION"),
            "message": str(body.get("message") or ""),
        }
        super().__init__(self.body["code"])


def _client_refusal(body: dict) -> dict:
    """What a session-less caller may see. The saved campaign stays on the host."""
    return {
        "ok": False,
        "applied": False,
        "code": body.get("code") or "NO_SESSION",
        "error": body.get("message") or "no session is attached to this connection",
    }


def _session_identity() -> tuple[str, str]:
    """The seat and role this request authenticated. Never read from a body."""
    seat = getattr(_request_ctx, "seat", None) or ""
    role = "gm" if getattr(_request_ctx, "gm", False) else "player"
    return str(seat), role


def procedure_command(host, body: dict) -> dict:
    """A live procedure command. The seat is the one this request claimed."""
    from .session import submit_procedure

    seat, role = _session_identity()
    return submit_procedure(host, body, seat=seat, role=role)


def procedure_projection(host) -> dict:
    """The committed procedure, as this request's seat is allowed to see it."""
    from .session import procedure_view

    seat, role = _session_identity()
    return procedure_view(host, seat=seat, role=role)
# Host-only faces: set dm_gm so multi-seat players holding the join token
# cannot read every sheet or call scenario/reset/ruleset mutations.
_GM_PATHS = frozenset({"/gm", "/edit", "/app", "/studio", "/rules", "/classic/gm"})
# Studio's browser build replaces these faces when it has been built.
_STUDIO_PAGES = frozenset({"/", "/play", "/console", "/join", "/gm"})
_GZIPPED: dict[Path, tuple[str, bytes]] = {}
_GZIP_LOCK = threading.Lock()


def _gzipped(path: Path, etag: str) -> bytes:
    """One compressed copy per build of each Studio file, made on first request."""
    with _GZIP_LOCK:
        cached = _GZIPPED.get(path)
        if cached is None or cached[0] != etag:
            cached = (etag, gzip.compress(path.read_bytes(), compresslevel=6, mtime=0))
            _GZIPPED[path] = cached
        return cached[1]


_STUDIO_FILES = {".js": "text/javascript; charset=utf-8", ".wasm": "application/wasm",
                 ".ttf": "font/ttf", ".css": "text/css; charset=utf-8"}
_PLAYER_PATHS = frozenset({"/", "/play", "/console", "/join", "/classic"})


# --------------------------------------------------------------------------- #
# Small formatting helpers (the phone shows the engine's numbers, not a model's)
# --------------------------------------------------------------------------- #
def _signed(n: int) -> str:
    return f"{int(n):+d}"


def _face_label(face) -> str:
    if not face:
        return "blank"
    return " + ".join(f"{k} {v}" for k, v in face.items())


def _pool_label(pool: dict) -> str:
    return ", ".join(f"{k} ×{v}" for k, v in pool.items() if v) or "empty"


def _effect_label(effect: dict) -> str:
    bits = []
    for key, val in (effect or {}).items():
        if key == "damage":
            bits.append(f"{val} damage")
        elif key == "heal":
            bits.append(f"heals {val}")
        elif key == "sanity":
            bits.append(f"sanity {_signed(int(val))}")
        elif key == "grant":
            items = val if isinstance(val, list) else [val]
            bits.append("gained " + ", ".join(str(i) for i in items))
        elif key == "journal":
            bits.append("journal updated")
        elif key == "condition":
            bits.append(f"condition: {val}")
        else:
            bits.append(f"{key}: {val}")
    return "; ".join(bits)


def describe_result(r: dict) -> str:
    """One readable system line for an engine result."""
    if r.get("status") == "waiting_roll":
        return "Waiting for the roll"
    kind = r.get("kind")
    if kind == "roll_round":
        shown = r.get("shown") or []
        bits = ", ".join(f"{d.get('die')} → {_face_label(d.get('face'))}" for d in shown)
        line = f"Rolled {bits}. Pool: {_pool_label(r.get('pool') or {})}."
        # Place-clock beats are spoken by the DM — never pasted onto the dice line.
        if r.get("sanity_to") is not None and r.get("sanity_from") != r.get("sanity_to"):
            line += f" Sanity {r.get('sanity_from')} → {r.get('sanity_to')}."
        return line
    if kind == "clock":
        return r.get("line") or r.get("note") or r.get("clock") or ""
    if kind == "use_ability":
        label = r.get("item_name") or r.get("item")
        text = f"{label}.{r.get('ability')}: {r.get('result')}"
        effect = r.get("effect") or {}
        dealt = int(r.get("damage") or 0)
        if dealt:
            who = r.get("target_name") or r.get("target") or "them"
            text += f" — {dealt} damage to {who}"
            if r.get("new_hp") is not None:
                text += f" (now {r.get('new_hp')} hp)"
            dice = r.get("damage_dice")
            if dice:
                text += f" [{', '.join(str(d) for d in dice)}]"
        elif effect:
            text += f" — {_effect_label(effect)}"
        elif r.get("result") in ("fail", "failure"):
            text += " — no damage"
        return text + "."
    if kind == "equip":
        if r.get("from_take"):
            return f"Took {r.get('item')} into hand."
        replaced = f" (stowed {r.get('replaced')})" if r.get("replaced") else ""
        return f"Readied {r.get('item')}{replaced}. It becomes active next round."
    if kind == "unequip":
        return f"Stowed {r.get('item')}."
    if kind in ("extinguish", "relight"):
        return str(r.get("note") or "")
    if kind == "strike":
        return (f"Bare fist: d20 {r.get('d20')} vs AC {r.get('ac')} → "
                f"{'hit' if r.get('hit') else 'miss'}"
                + (f", {r.get('damage')} damage" if r.get("damage") else "") + ".")
    if kind == "improvise":
        label = r.get("item_name") or r.get("item")
        text = f"{label}.{r.get('ability')}: {r.get('result')}"
        effect = r.get("effect") or {}
        dealt = int(r.get("damage") or 0)
        if dealt:
            who = r.get("target_name") or r.get("target") or "them"
            text += f" — {dealt} damage to {who}"
            if r.get("new_hp") is not None:
                text += f" (now {r.get('new_hp')} hp)"
        elif effect:
            text += f" — {_effect_label(effect)}"
        return text + (" It breaks." if r.get("broken") else "") + "."
    if kind == "check":
        res = r.get("result") or {}
        if res.get("level"):
            return (f"{res.get('ability', 'check')}: {res.get('roll')} is a {res.get('level')} "
                    f"(rating {res.get('value')}, {res.get('difficulty')} needed).")
        return (f"{res.get('ability', 'check')}: {res.get('total')} vs DC "
                f"{res.get('dc')} → {'success' if res.get('success') else 'fail'}.")
    if kind == "attack":
        res = r.get("result") or {}
        return (f"attack: {res.get('total')} vs AC {res.get('ac')} → "
                f"{'hit' if res.get('hit') else 'miss'}"
                + (f", {res.get('damage')} damage" if res.get("damage") else "") + ".")
    if kind == "react":
        p = r.get("pending_attack") or {}
        c = r.get("counter") or p.get("last_counter") or {}
        face = c.get("d20")
        rolled = f" d20 {face}" if face is not None else ""
        if c.get("success"):
            landed = "you slip it" if not p.get("would_hit") else "it still hits"
            return (f"You {r.get('reaction')}{rolled}: {landed}. "
                    f"Effective AC {p.get('effective_ac')}.")
        # D-038: a failed counter is final, and the engine words it ("You failed to
        # dodge — the blow lands."), so no second try is hinted at.
        lands = str(c.get("text") or c.get("note") or "").strip() or "The counter fails — the blow lands."
        return f"{lands} (d20 {face})" if face is not None else lands
    if kind == "omen":
        return r.get("line") or r.get("effect") or "An omen takes hold."
    if kind == "death":
        return r.get("line") or "You die."
    if kind == "victory":
        return r.get("line") or "The case is closed."
    if kind == "rout":
        return r.get("line") or "The town comes apart. Run."
    if kind == "cure":
        spent = ", ".join(f"{n} {k}" for k, n in (r.get("cost") or {}).items())
        return f"{r.get('name') or 'The omen'} clears. Spent {spent}."
    if kind == "enemy_attack":
        hit = "hit" if r.get("hit") else "miss"
        ac = r.get("effective_ac", r.get("ac"))
        dealt = int(r.get("damage") or 0)
        extra = f", {dealt} damage" if hit == "hit" and dealt else ""
        who = r.get("attacker_name") or "An enemy"
        named = str(r.get("attack_name") or "").strip()
        verb = f"{who} · {named}" if named else f"{who} strikes"
        pick = r.get("attack_choice") if isinstance(r.get("attack_choice"), dict) else None
        if pick and named:
            verb = f"{verb} ({pick.get('die')} {pick.get('face')})"
        faces = r.get("dice") or [r.get("d20")]
        shown = " · ".join(str(d) for d in faces if d is not None)
        line = str(r.get("attack_line") or "").strip()
        bits = [f"{verb}: d20 {shown} vs AC {ac} → {hit}{extra}."]
        if line and hit == "hit":
            bits.append(line)
        return " ".join(bits)
    if kind in ("damage", "heal"):
        return f"{r.get('kind')}: now {r.get('new_hp')} hp."
    if kind == "transfer":
        return (f"{r.get('item')}: {r.get('from')} → {r.get('to')}."
                if r.get("ok", True) else f"{r.get('item')}: transfer rejected.")
    if kind == "take":
        name = r.get("name") or r.get("item")
        return f"You take the {name}."
    if kind == "depart":
        return "He casts off with you. The slipway falls behind."
    if kind == "remain":
        return "The captain leaves you on the dock."
    if kind == "glance":
        return r.get("note") or "You look around."
    if kind == "look":
        return r.get("note") or "You look into the fog."
    if kind == "study":
        return r.get("note") or "You study the mark."
    if kind == "recall":
        return r.get("note") or "You remember the mark."
    if kind == "examine":
        return r.get("note") or "You look closer."
    if kind == "read":
        return r.get("note") or "You read it."
    if kind == "talk":
        if r.get("perform") or not str(r.get("text") or "").strip():
            # Spoken reply is GM/Mnestic — no canned engine dump.
            if r.get("sanity_to") is not None and r.get("sanity_from") != r.get("sanity_to"):
                return f"Sanity {r.get('sanity_from')} → {r.get('sanity_to')}."
            return ""
        text = r.get("text") or "The captain speaks."
        if r.get("sanity_to") is not None and r.get("sanity_from") != r.get("sanity_to"):
            text += f" Sanity {r.get('sanity_from')} → {r.get('sanity_to')}."
        return text
    if kind == "roll":
        return f"{r.get('formula')} = {r.get('total')}."
    if kind == "move":
        if r.get("stayed"):
            return ""
        name = r.get("name") or r.get("location")
        desc = str(r.get("description") or "").strip()
        woke = str(r.get("woke") or "").strip()
        # Offline fallback only — live play narrates via the DM. Never "You come to".
        bits = []
        if name:
            bits.append(str(name))
        if desc:
            bits.append(desc)
        if woke:
            bits.append(woke)
        return " ".join(bits)
    if kind == "force_exit":
        note = str(r.get("note") or "").strip()
        name = str(r.get("name") or r.get("location") or "the door").strip()
        if r.get("already_open"):
            return f"{name} is already open."
        if note:
            return note
        if r.get("opened"):
            return f"You force your way into {name}."
        return f"The way into {name} holds."
    if kind == "objective":
        status = r.get("status") or "open"
        name = r.get("name") or "aim"
        if status == "complete":
            return f"{name} — complete."
        return f"Objective {name}: {status}."
    if kind == "objective_update":
        return f"Objective: {r.get('description') or r.get('name') or 'aim'}"
    if kind == "condition":
        return "Condition changed."
    if kind == "fact":
        return "A fact was recorded."
    if kind == "face_points":
        n = r.get("amount") or 0
        why = r.get("reason") or "progress"
        return f"You earn {n} face-point{'s' if n != 1 else ''} ({why})."
    if kind == "spend_face":
        return (f"You spend a face-point on the {r.get('die') or 'die'} die "
                f"({r.get('attribute')}).")
    if kind == "third_die":
        if r.get("already"):
            return "A third die is already yours."
        return "A third die unlocks — blank faces waiting for face-points."
    if kind == "quilp_bargain":
        return r.get("text") or "Quilp keeps his bargain."
    if kind == "advance_turn":
        return "Turn ended."
    if kind == "kernel_action":
        label = r.get("label") or "Action"
        face = r.get("roll")
        if outcome := r.get("outcome"):
            result = outcome["label"]
            if struggle := r.get("struggle"):
                return (f"{label} — {result} ({struggle['strength']} to {struggle['opposition']} "
                        f"{struggle['icon']}).")
            return f"{label} — {face}, {result}." if face is not None else f"{label} — {result}."
        return f"{label} — {face}, {'hit' if r.get('hit') else 'miss'}." if face is not None else f"{label}."
    if kind == "quorum_move":
        return _describe_quorum_move(r)
    return json.dumps(r, ensure_ascii=False)


_QUORUM_OPS = {
    "propose": "insert_warrant",
    "challenge": "open_challenge",
    "cite": "add_cites",
    "revise": "amend_warrant",
    "retrieve": "reveal_fact",
    "seal": "seal_frame",
    "pass": "wait",
}


def _quorum_role_label(r: dict) -> str:
    """Authored role label for a Frame result. Never the raw stored id."""
    from .creation.quorum import role_label

    labelled = str(r.get("role_label") or "").strip()
    if labelled:
        return labelled
    return role_label(str(r.get("role") or ""))


def _describe_quorum_move(r: dict) -> str:
    """Human line for a Quorum protocol result — never raw JSON in the log."""
    move = str(r.get("move") or "").strip().lower()
    op = str(r.get("op") or _QUORUM_OPS.get(move) or "").strip()
    if not op and r.get("warrant"):
        op = "insert_warrant"
    actor = str(r.get("actor") or "").strip()
    name = str(r.get("actor_name") or "").strip()
    who = name or (actor if actor and actor != "pc" else "A player")
    role = _quorum_role_label(r)
    if role and role != who:
        who = f"{who} ({role})"
    bits: list[str] = []
    if op == "insert_warrant":
        warrant = r.get("warrant") or {}
        text = str(warrant.get("text") or "").strip() or "a warrant"
        cites = warrant.get("cites") or []
        cite = ", ".join(str(c) for c in cites if str(c).strip()) if cites else (
            "honest Gap" if warrant.get("gap") else "no cites")
        verb = "proposes" if move == "propose" else "writes a warrant"
        bits.append(f"{who} {verb}: {text} [{cite}].")
    elif op == "open_challenge":
        ch = r.get("challenge") or {}
        bits.append(f"{who} challenges warrant {ch.get('warrant') or '?'}.")
    elif op == "add_cites":
        cites = r.get("cites") or []
        bits.append(
            f"{who} cites {', '.join(str(c) for c in cites) or 'Ledger facts'} "
            f"onto {r.get('warrant_id') or 'a warrant'}.")
    elif op == "amend_warrant":
        if r.get("struck"):
            bits.append(f"{who} strikes warrant {r.get('warrant_id') or '?'} from the Frame.")
        else:
            bits.append(f"{who} revises warrant {r.get('warrant_id') or '?'}.")
    elif op == "reveal_fact":
        check = r.get("check") or {}
        if check.get("success") and r.get("fact"):
            fact = r.get("fact") or {}
            bits.append(
                f"{who} retrieves into the Ledger: "
                f"{fact.get('id') or '?'} — {fact.get('text') or 'a fact'}.")
        else:
            bits.append(f"{who} retrieves — cache undisturbed.")
    elif op == "seal_frame":
        dig = r.get("digest") or "?"
        seals = r.get("seals") or {}
        n = len(seals) if isinstance(seals, dict) else 0
        bits.append(f"{who} Seals digest {dig} ({n} Seal{'s' if n != 1 else ''} on the Frame).")
    elif op == "wait":
        bits.append(f"{who} passes this Pulse.")
    else:
        bits.append(f"{who} takes a Frame move.")
    if r.get("attention_spent"):
        bits.append(f"Attention −{r.get('attention_spent')} (now {r.get('attention')}).")
    if r.get("struck"):
        struck = r.get("struck") or []
        if isinstance(struck, list) and struck and move != "revise":
            bits.append(f"Struck unanswered: {', '.join(str(x) for x in struck)}.")
    if r.get("pulse_closed"):
        bits.append(
            f"Pulse closes — ticks {r.get('ticks', '?')}, "
            f"drift {r.get('drift', '?')}.")
    if r.get("locked"):
        bits.append(f"Frame locked on digest {r.get('digest') or '?'}.")
    if r.get("failed"):
        bits.append(str(r.get("fail_reason") or "The cell fails."))
    return " ".join(bits).strip()


def _check_info(check) -> dict | None:
    if not check:
        return None
    return {
        "ability": check.get("ability"),
        "dc": check.get("dc"),
        "tag": check.get("tag"),
        "partial": check.get("partial"),
    }


def _needs_target(ab: dict) -> bool:
    for key in ("effect", "partial_effect", "fail_effect"):
        if "damage" in (ab.get(key) or {}):
            return True
    return False


# --------------------------------------------------------------------------- #
# The app: one campaign, one session, one in-memory transcript
# --------------------------------------------------------------------------- #
def _cookie_flags(*, secure: bool = False) -> str:
    """Cookie attributes for LAN HTTP or WWW HTTPS (via TLS terminator)."""
    flags = "Path=/; HttpOnly; SameSite=Lax"
    if secure:
        flags += "; Secure"
    return flags


def _written_concept(data: dict) -> str:
    """Short cast-card tag for the scenario's written PC — not the background essay."""
    concept = str(data.get("concept") or "").strip()
    if concept:
        return concept
    background = str(data.get("background") or "").strip()
    for key in ("occupation", "class", "playbook"):
        value = str(data.get(key) or "").strip()
        if not value:
            continue
        # Party load may copy background into occupation when occupation is blank.
        if background and value == background:
            continue
        return value
    return ""


def _stamp_campaign_provenance(
    campaign, store: StateStore, scenario, *, seed: int | None,
    play_source: str = "human", deterministic: bool = True,
    scenario_path: str | None = None,
) -> None:
    """Pin scenario version and write playtest provenance onto a new campaign."""
    document = dict(getattr(scenario, "raw", None) or {})
    revision = store.upsert_scenario_version(scenario.id, document, source="play")
    campaign.scenario_revision = revision
    campaign.play_source = play_source or "human"
    if deterministic:
        if seed is None:
            seed = secrets.randbelow(2**31 - 1) + 1
        campaign.seed = int(seed)
        campaign.deterministic = True
    else:
        campaign.seed = None
        campaign.deterministic = False
    # Keep document_revision (path-bound) available for /api/state when path known.
    if scenario_path:
        try:
            campaign._document_revision = document_revision(scenario_path, document)  # noqa: SLF001
        except Exception:
            pass


class App:
    def __init__(self, scenario, engine: Engine, store: StateStore, provider: Provider,
                 token: str, base_campaign: str, seed: int | None = None,
                 transcriber=None, public_url: str | None = None, manual: bool = False,
                 guest_token: str | None = None, play_source: str = "human",
                 deterministic: bool = True) -> None:
        self.scenario = scenario
        self.engine = engine
        self.store = store
        self.provider = provider
        self.token = token
        self.guest_token = guest_token
        if guest_token == token:
            raise ValueError("Host and guest credentials must be distinct.")
        self.base_campaign = base_campaign
        self.seed = seed
        self.play_source = play_source or "human"
        self.deterministic = bool(deterministic)
        self.public_url = (public_url or "").rstrip("/") or None
        self.session = Session(scenario, engine, provider=provider, manual=manual)
        self._hold_live_rolls()
        self.presence = SessionHost(
            store=store,
            path=getattr(store, "path", None),
            campaign_id=str(engine.campaign.id),
        )
        self.presence.restore(str(engine.campaign.id))
        self.transcript: list[dict] = []
        self.last_gate: dict | None = None
        self.last_theater: dict | None = None
        self.last_incoming: dict | None = None
        self.last_omen: dict | None = None
        self.last_shown: list | None = None
        self.last_check: dict | None = None
        self.last_attack: dict | None = None
        self.last_turn_ms: int | None = None
        # The most recent item the player gained or lost this turn, surfaced as a
        # callout on the phone ("You found the Brass Key" / "You gave it to Knott").
        self.last_callout: dict | None = None
        self.last_held_turn: dict | None = None
        self.last_roll_prior_token: int | None = None
        # Monotonic table revision for remote /api/state polling (ETag).
        self.state_revision = 1
        self.listen_port = 0
        self.transcriber = transcriber or get_transcriber()
        self.index_html = self._load_index()
        self.gm_html = self._load_gm()
        self.seats = SeatRegistry.for_store(getattr(store, "path", None), engine.campaign.id)
        self.seats.prune_unknown({e.id for e in self.seats.party_entities(engine.campaign)})
        # One re-entrant lock over all engine mutations/reads, so a threaded request
        # can never see or write a half-applied campaign. See module docstring.
        self.lock = threading.RLock()
        self.turn_pending = threading.Event()
        self.turn_view: App | None = None
        self._write_enabled = True
        loc = self._location_name()
        self.transcript.append({
            "role": "system",
            "text": f"Campaign {engine.campaign.id} at {loc}. "
                    f"GM: {'human' if manual else provider.name}.",
        })
        self._transcript_written: tuple[str, str] | None = None
        self._resume_transcript()
        self._publish_campaign()
        bind_engine_session(self.engine, self.presence, TABLE_CONNECTION, role="gm")
        bind_engine_session(self.session.engine, self.presence, TABLE_CONNECTION, role="gm")

    def _campaign_snapshot(self) -> dict:
        """The saved campaign both connections read. Timestamps are not part of it."""
        return json.loads(json.dumps(self.engine.campaign.state_signature(), default=str))

    def _publish_campaign(self) -> None:
        """Store the live campaign once and keep this table attached to it.

        A connection that was reading an older campaign is detached. A connection
        already on this save stays, so a second reader keeps the same campaign.
        """
        campaign_id = str(self.engine.campaign.id)
        saved = self.presence.save(campaign_id, self._campaign_snapshot())
        if not saved.get("ok"):
            raise ProcedureError(str(saved.get("message") or "could not save the campaign"))
        for connection_id, attached_to in list(self.presence.state["connections"].items()):
            if attached_to != campaign_id:
                self.presence.detach(connection_id)
        if self.presence.state["connections"].get(TABLE_CONNECTION) != campaign_id:
            attached = self.presence.attach(TABLE_CONNECTION, campaign_id)
            if not attached.get("ok"):
                raise ProcedureError(str(attached.get("message") or "could not attach the table"))

    def attach_connection(self, connection_id: str) -> dict:
        """A second connection reads the campaign this table already saved."""
        return self.presence.attach(str(connection_id), str(self.engine.campaign.id))

    def record_host_claim(self, seat_id: str) -> dict | None:
        """Copy a seat this table already verified onto the Rust session host."""
        held = self.seats.claims.get(str(seat_id))
        if held is None:
            return None
        claim = getattr(self.presence, "claim", None)
        if not callable(claim):
            return None
        return claim(str(seat_id), held.seat_id, held.claim_id)

    def detach_connection(self, connection_id: str) -> dict:
        """Leave the session. The saved campaign remains for the other connections."""
        return self.presence.detach(str(connection_id))

    def _bind_request_session(self, engine) -> None:
        """The applying connection is the seat or table this request already proved."""
        connection_id = getattr(_request_ctx, "connection_id", None)
        if not isinstance(connection_id, str) or not connection_id.strip():
            connection_id = TABLE_CONNECTION
        role = "gm" if getattr(_request_ctx, "gm", False) or connection_id == TABLE_CONNECTION else "player"
        if connection_id != TABLE_CONNECTION:
            self.attach_connection(connection_id)
            self.record_host_claim(connection_id)
        bind_engine_session(engine, self.presence, connection_id, role=role)

    def _refusal_for_command(self) -> dict | None:
        """Ask the gate. ``None`` means this connection has a session.

        The gate does not apply the command. A refusal leaves its state, and
        the caller must not write the campaign.
        """
        connection_id = getattr(_request_ctx, "connection_id", None)
        if not isinstance(connection_id, str) or not connection_id.strip():
            connection_id = TABLE_CONNECTION
        result = self.presence.gate(connection_id)
        if result.get("ok"):
            return None
        return result

    def _transcript_path(self) -> Path | None:
        return campaign_sidecar(self.store.path, self.engine.campaign.id, "live-transcript.json")

    def _resume_transcript(self) -> None:
        """The phone's narration lives in memory. Keep it across a restart."""
        campaign_id = self.engine.campaign.id
        contents = self.store.read_transcript(campaign_id)
        from_database = contents is not None
        try:
            if contents is None:
                path = self._transcript_path()
                if path is None or not path.exists():
                    return
                contents = path.read_text(encoding="utf-8")
            saved = json.loads(contents)
        except (OSError, json.JSONDecodeError):
            return
        if not isinstance(saved, dict):
            return
        lines = saved.get("transcript")
        if saved.get("campaign_id") == self.engine.campaign.id and isinstance(lines, list) and lines:
            if from_database:
                self._transcript_written = (campaign_id, contents)
            self.transcript = lines
            if isinstance(saved.get("last_shown"), list):
                self.last_shown = saved["last_shown"]
            if isinstance(saved.get("last_gate"), dict):
                self.last_gate = saved["last_gate"]
            if isinstance(saved.get("last_theater"), dict):
                self.last_theater = saved["last_theater"]
            elif self.last_gate:
                self.last_theater = dict(self.last_gate)
            if isinstance(saved.get("last_omen"), dict):
                self.last_omen = saved["last_omen"]
            if isinstance(saved.get("last_incoming"), dict):
                self.last_incoming = saved["last_incoming"]
            if isinstance(saved.get("last_check"), dict):
                self.last_check = saved["last_check"]
            if isinstance(saved.get("last_attack"), dict):
                self.last_attack = saved["last_attack"]

    def _dump_transcript(self) -> str:
        return json.dumps({
            "campaign_id": self.engine.campaign.id,
            "transcript": self.transcript[-80:],
            "last_shown": self.last_shown,
            "last_gate": self.last_gate,
            "last_theater": self.last_theater,
            "last_omen": self.last_omen,
            "last_incoming": self.last_incoming,
            "last_check": self.last_check,
            "last_attack": self.last_attack,
        }, ensure_ascii=False)

    def _persist_transcript(self) -> None:
        if not self._write_enabled:
            return
        campaign_id = self.engine.campaign.id
        contents = self._dump_transcript()
        if self._transcript_written != (campaign_id, contents):
            self.store.save_transcript(campaign_id, contents)
            self._transcript_written = (campaign_id, contents)

    @staticmethod
    def _load_index() -> str:
        path = WEB_DIR / "index.html"
        try:
            return path.read_text(encoding="utf-8")
        except OSError:
            return ("<!doctype html><meta name=viewport content='width=device-width'>"
                    "<h1>dmcore/web/index.html is missing</h1>")

    @staticmethod
    def _load_editor() -> str:
        path = WEB_DIR / "editor.html"
        try:
            return path.read_text(encoding="utf-8")
        except OSError:
            return ("<!doctype html><meta name=viewport content='width=device-width'>"
                    "<h1>dmcore/web/editor.html is missing</h1>")

    @staticmethod
    def _load_page(name: str) -> str:
        path = WEB_DIR / name
        try:
            return path.read_text(encoding="utf-8")
        except OSError:
            return f"<!doctype html><h1>{name} is missing</h1>"

    @staticmethod
    def _load_gm() -> str:
        path = WEB_DIR / "gm.html"
        try:
            return path.read_text(encoding="utf-8")
        except OSError:
            return ("<!doctype html><meta name=viewport content='width=device-width'>"
                    "<h1>dmcore/web/gm.html is missing</h1>")

    # -- payloads --
    def _cookie_header(self, *pairs: tuple[str, str], secure: bool = False,
                       clear: tuple[str, ...] = ()) -> list[str]:
        flags = _cookie_flags(secure=secure)
        out = [f"{name}={value}; {flags}" for name, value in pairs if value]
        for name in clear:
            out.append(f"{name}=; {flags}; Max-Age=0")
        return out

    def join_url(self, host_header: str = "") -> str:
        """Absolute URL for the QR / phone lobby."""
        return table_host.join_url(
            public_url=self.public_url or "",
            host_header=host_header,
            port=_port_from_host(host_header),
            token=self.token,
            guest_token=self.guest_token or "",
            lan_ips=lan_ips(),
        )

    def bump_state_revision(self) -> int:
        """Advance the table revision so remote pollers refetch /api/state."""
        self.state_revision = int(self.state_revision or 0) + 1
        return self.state_revision

    def rotate_guest_invite(self) -> str:
        """Issue a new guest join token; host token stays put.

        Call when the invite leaked or when a WWW table started without a
        guest credential. Existing guest cookies stop matching after rotate.
        """
        new = secrets.token_urlsafe(24)
        while new == self.token:
            new = secrets.token_urlsafe(24)
        self.guest_token = new
        self.bump_state_revision()
        return new

    def ensure_guest_invite(self) -> str:
        """Return the guest join token, creating one if the table lacked it."""
        if self.guest_token:
            return self.guest_token
        return self.rotate_guest_invite()

    def gm_desk(self) -> gm_desk.Desk:
        """The GM's notes, maps, tables and player screen for this campaign."""
        cid = self.engine.campaign.id
        desk = getattr(self, "_gm_desk", None)
        if desk is None or desk.campaign_id != cid:
            path = campaign_sidecar(getattr(self.store, "path", None), cid, "gm-desk.json")
            desk = gm_desk.Desk(cid, path, genre=gm_desk.genre_for(self.scenario.ruleset))
            self._gm_desk = desk
        return desk

    def gm_act(self, body: dict) -> dict:
        return gm_desk.act(self, body)

    def _party_pcs(self) -> list:
        return self.seats.party_entities(self.engine.campaign)

    def _pc(self):
        """The seated player character for this request (or the solo/default PC)."""
        seat = getattr(_request_ctx, "seat", None)
        gm = bool(getattr(_request_ctx, "gm", False))
        party = self._party_pcs()
        if seat:
            ent = self.engine.campaign.entity(seat)
            if ent is None or ent.kind != "pc":
                raise RuntimeError(f"no seat {seat!r}")
            return ent
        legacy = self.engine.campaign.entity("pc")
        if legacy is not None:
            return legacy
        if len(party) == 1:
            return party[0]
        if gm and party:
            return party[0]
        raise RuntimeError("claim a seat at /join before playing")

    def _actor(self) -> str:
        return self._pc().id

    def _public_party(self) -> list[dict]:
        rows = []
        for e in self._party_pcs():
            claim = self.seats.claims.get(e.id)
            rows.append({
                "id": e.id,
                "name": e.name,
                "open": claim is None,
                "filled": claim is not None,
                "hp": e.hp,
                "max_hp": e.max_hp,
                "conditions": list(e.conditions or []),
                "portrait": portrait_public_url(str(e.data.get("portrait") or "")),
            })
        return rows

    def _pc_sheet_public(self, e) -> dict:
        """GM / roster sheet without private pack contents."""
        return {
            "id": e.id, "name": e.name, "hp": e.hp, "max_hp": e.max_hp,
            "ac": e.ac, "sanity": e.data.get("sanity"),
            "max_sanity": e.data.get("max_sanity"),
            "conditions": list(e.conditions or []),
            "aspects": list(e.data.get("aspects") or []),
            "fate_points": e.data.get("fate_points"),
            "stress": e.data.get("stress"),
            "physical_stress": e.data.get("physical_stress"),
            "mental_stress": e.data.get("mental_stress"),
            "skills": dict(e.data.get("skills") or {}),
            "role": e.data.get("role") or "",
            "attention": e.data.get("attention"),
            "refresh_attention": e.data.get("refresh_attention"),
            "portrait": portrait_public_url(str(e.data.get("portrait") or "")),
            "look": str(e.data.get("look") or ""),
            "background": str(e.data.get("background") or ""),
        }

    def seats_payload(self, host_header: str = "", *, gm: bool = False) -> dict:
        return {
            "ok": True,
            "join_url": self.join_url(host_header),
            "public_url": self.public_url,
            "seats": self.seats.roster(self.engine.campaign, reveal_claims=False),
            "party": (
                [self._pc_sheet_public(e) for e in self._party_pcs()] if gm else self._public_party()
            ),
        }

    def claim_seat(self, seat_id: str, *, reclaim_id: str | None = None,
                   label: str = "") -> tuple[bool, str | None, dict | None]:
        seat = str(seat_id or "").strip()
        existing = self.seats.claims.get(seat)
        was_reclaim = bool(
            existing is not None and reclaim_id
            and secrets.compare_digest(existing.claim_id, reclaim_id))
        try:
            claim = self.seats.claim(
                seat, self.engine.campaign, label=label, reclaim_id=reclaim_id)
        except KeyError:
            return False, "no such seat", None
        except PermissionError:
            return False, "seat taken", None
        attached = self.attach_connection(claim.seat_id)
        if not attached.get("ok"):
            self.seats.release(claim.seat_id)
            return False, str(attached.get("message") or "no session"), None
        hosted = self.record_host_claim(claim.seat_id)
        if hosted is not None and not hosted.get("ok"):
            self.seats.release(claim.seat_id)
            self.detach_connection(claim.seat_id)
            return False, str(hosted.get("message") or "could not claim the seat"), None
        if not was_reclaim:
            self.bump_state_revision()
        return True, None, {"seat": claim.seat_id, "claim_id": claim.claim_id, "name": claim.label}

    def release_seat(self, seat_id: str) -> tuple[bool, str | None]:
        seat = str(seat_id or "").strip()
        if not self.seats.release(seat):
            return False, "seat was already open"
        self.detach_connection(seat)
        self.bump_state_revision()
        return True, None

    def _loop_url(self, name: str) -> str:
        """A playable URL for a location loop, or empty when the file is absent."""
        found = resolve_loop(getattr(self, "scenario_path", "") or "", name)
        return f"/audio/{found.name}" if found is not None else ""

    def _footsteps_url(self, surface: str) -> str:
        """One-shot footsteps for a walking surface, or empty when absent."""
        kind = re.sub(r"[^a-z0-9]+", "", str(surface or "").strip().lower())
        if not kind:
            return ""
        return self._loop_url(f"footsteps-{kind}.mp3")

    def _sfx_url(self, ref) -> dict | None:
        """Turn an authored {file, gain?} into a playable {url, file, gain?}."""
        from .scenario import parse_sound_ref
        parsed = parse_sound_ref(ref)
        if not parsed:
            return None
        url = self._loop_url(parsed["file"])
        if not url:
            return None
        out = {"url": url, "file": parsed["file"]}
        if "gain" in parsed:
            out["gain"] = parsed["gain"]
        return out

    def _resolve_result_sfx(self, result: dict) -> dict:
        """Rewrite engine sfx file refs on a result (and its gate bands) to URLs."""
        if not isinstance(result, dict):
            return result
        out = dict(result)
        if out.get("sfx"):
            resolved = self._sfx_url(out["sfx"])
            if resolved:
                out["sfx"] = resolved
            else:
                out.pop("sfx", None)
        gate = out.get("gate")
        if isinstance(gate, dict):
            gate = dict(gate)
            band_sfx = gate.get("band_sfx")
            if isinstance(band_sfx, dict):
                resolved_bands = {}
                for key, raw in band_sfx.items():
                    hit = self._sfx_url(raw)
                    if hit:
                        resolved_bands[str(key)] = hit
                if resolved_bands:
                    gate["band_sfx"] = resolved_bands
                else:
                    gate.pop("band_sfx", None)
            out["gate"] = gate
        return out

    def _ambience_layer_payload(self, loc) -> list[dict]:
        """Primary ambience plus optional stacked beds for the phone mixer."""
        rows: list[dict] = []
        seen: set[str] = set()

        def add(name: str, gain: float | None = None) -> None:
            url = self._loop_url(name)
            if not url or url in seen:
                return
            seen.add(url)
            row = {"url": url, "file": name}
            if gain is not None:
                row["gain"] = float(gain)
            rows.append(row)

        if loc is None:
            return rows
        primary = str(getattr(loc, "ambience", "") or "").strip()
        if primary:
            gain = getattr(loc, "ambience_gain", None)
            try:
                primary_gain = float(gain) if gain is not None else 0.82
            except (TypeError, ValueError):
                primary_gain = 0.82
            add(primary, primary_gain)
        for raw in list(getattr(loc, "ambience_layers", None) or []):
            if isinstance(raw, dict):
                name = str(raw.get("file") or raw.get("name") or "").strip()
                gain = raw.get("gain")
                try:
                    gain_f = float(gain) if gain is not None else 0.32
                except (TypeError, ValueError):
                    gain_f = 0.32
                add(name, gain_f)
            else:
                add(str(raw or "").strip(), 0.32)
        return rows

    def _location_name(self) -> str:
        c = self.engine.campaign
        loc = self.scenario.location(c.current_location) if c.current_location else None
        return loc.name if loc else (c.current_location or "somewhere")

    def _close_stuck_plea(self) -> None:
        """Finish a plea that already took the boat and left you on the dock.

        A later roll clears last_gate, so the transcript is the record.
        """
        eng = self.engine
        if eng.campaign.status != "active":
            return
        pc = self._pc()
        scene = eng._scene(pc, create=False)
        if scene.get("captain") != "escaped":
            return
        line = ""
        gate = self.last_gate if isinstance(self.last_gate, dict) else None
        if (gate and str(gate.get("action") or "") == "Pleading to leave"
                and gate.get("outcome") in ("success", "crit")):
            line = str((gate.get("bands") or {}).get("success") or "").strip()
        if not line:
            for entry in reversed(self.transcript):
                meta = entry.get("meta") if isinstance(entry.get("meta"), dict) else {}
                if meta.get("topic") != "plea" or meta.get("captain") != "escaped":
                    continue
                spoken = str(entry.get("text") or "").strip()
                nested = meta.get("gate") if isinstance(meta.get("gate"), dict) else {}
                line = spoken or str((nested.get("bands") or {}).get("success") or "").strip()
                break
        if not line:
            return
        eng._left_with_the_skiff(pc, line)
        eng._save()

    def state_payload(self) -> dict:
        c = self.engine.campaign
        pc = self._pc()
        loc = self.scenario.location(c.current_location) if c.current_location else None
        profile = profile_for(c.ruleset, runtime_spec=self.engine.runtime_spec)
        if (getattr(self.engine, "procedure_doc", None) is not None
                and getattr(self.engine, "_check_spec", None) is None):
            # Never send the authored document (including hidden fact IDs) to the desk.
            from .systems import normalize_layout
            profile = dict(profile, runtime_status="procedures", engine=True)
            profile.pop("procedures", None)
            profile["layout"] = normalize_layout(profile, profile.get("layout"))
        # A plea that already succeeded used to leave you standing on the dock.
        self._close_stuck_plea()
        # Saved die_count / die_sides reshape existing characters before the UI
        # paints the pool, so a rules change is visible without waiting for Roll.
        if (profile.get("sheet") == "dice"
                and isinstance(pc.data.get("dice"), list)
                and pc.data.get("dice")):
            self.engine._aligned_dice(pc)
        pool = pc.data.get("pool") or {}
        light_tier = self.engine._actor_light_tier(pc)
        # A dead fight must not keep combat chrome or the doors up for this snapshot.
        self.engine._settle_threat()
        in_combat = self.engine.in_combat(pc.id) if c.ruleset == "dicebound" else False
        authored = self._kernel_panel(pc)
        pending = ((c.procedure_state or {}).get("pending")
                   if isinstance(c.procedure_state, dict) else None)
        from .procedure_play import _waiting
        waiting = _waiting(pending, pc.id) if pending else ""
        roll_continue = bool(
            isinstance(pending, dict)
            and pending.get("kind") == "waiting_roll"
            and self._may_continue(pending)
        )
        if isinstance(authored, dict):
            authored = dict(authored)
            authored.setdefault("waiting", waiting)

        def _ability_rows(card_abilities) -> list:
            rows = []
            for ab in card_abilities or []:
                if not isinstance(ab, dict):
                    continue
                cost = {str(k): int(v) for k, v in (ab.get("cost") or {}).items()}
                gaps = affordability_gaps(pool, cost)
                rows.append({
                    "name": ab.get("name") or ab.get("id"),
                    "cost": cost,
                    "check": _check_info(ab.get("check")),
                    "affordable": not gaps,
                    "gaps": gaps,
                    "needs_target": _needs_target(ab),
                    "effect_blurb": _effect_label(ab.get("effect") or {}),
                    "partial_blurb": _effect_label(ab.get("partial_effect") or {})
                        if ab.get("partial_effect") else "",
                    "fail_blurb": _effect_label(ab.get("fail_effect") or {})
                        if ab.get("fail_effect") else "",
                })
            return rows

        hand = []
        for raw in pc.inventory:
            card = raw
            if isinstance(raw, str):
                world = self.engine._world_item(raw)
                if world is None:
                    continue
                card = {
                    "id": world.id, "name": world.name,
                    "kind": world.data.get("kind"), "effect": world.data.get("effect"),
                    "abilities": list(world.data.get("abilities") or []),
                }
            if not isinstance(card, dict):
                continue
            world = self.engine._world_item(str(card.get("id") or ""))
            readable = bool(world is not None and self.engine._page_note(world))
            unread = bool(world is not None and self.engine._pack_item_unread(pc, world))
            hand.append({
                "id": card.get("id"),
                "name": card.get("name"),
                "kind": card.get("kind"),
                "readable": readable,
                "unread": unread,
                "abilities": _ability_rows(card.get("abilities")),
                "light": int((world.data.get("light") if world is not None else 0) or 0),
                "lit": bool(world is None or world.data.get("lit") is not False),
                "can_light": bool(world is not None and world.data.get("lit") is False
                                  and self.engine.can_relight(pc.id, world.id)),
            })

        # The two hands (D-019). An item readied this round is held but not yet
        # active; the phone shows the wait instead of letting the player discover
        # it through a rejection.
        token = int(pc.data.get("round_token", 0) or 0)
        ready_map = pc.data.get("hand_ready") or {}
        hands = []
        for item_id in self.engine._hands(pc):
            world = self.engine._world_item(item_id)
            ready_at = int(ready_map.get(item_id, 0) or 0)
            hands.append({
                "id": item_id,
                "name": world.name if world is not None else item_id,
                "ready": token >= ready_at,
                "ready_in": max(0, ready_at - token),
                "light": int((world.data.get("light") if world is not None else 0) or 0),
                "lit": bool(world is None or world.data.get("lit") is not False),
                "can_light": bool(world is not None and world.data.get("lit") is False
                                  and self.engine.can_relight(pc.id, world.id)),
            })

        scene = self.engine.scene(pc.id)
        revealed = {str(i) for i in (scene.get("revealed") or [])}
        held = set()
        for card in pc.inventory:
            if isinstance(card, dict) and card.get("id"):
                held.add(card["id"])
            elif isinstance(card, str):
                held.add(card)
        seen_places = {str(i) for i in (scene.get("features") or [])}
        examined = {str(i) for i in (scene.get("examined") or [])}
        here = c.entities.get(c.current_location)
        features = (here.data.get("features") or []) if here is not None else []
        places = []
        for f in features:
            fid = str(f.get("id") or "")
            if fid not in seen_places:
                continue
            # Open items are pickup cards. A place is listed when it is scenery
            # or still has something tucked away.
            tucked = []
            open_item = False
            for e in c.entities.values():
                if e.kind != "object" or e.data.get("feature") != fid:
                    continue
                if e.data.get("tucked"):
                    if e.id not in revealed and e.id not in held:
                        tucked.append(e.id)
                elif e.id not in held and e.data.get("at") == c.current_location:
                    # A held lantern is not still sitting on the barrel.
                    open_item = True
            if tucked:
                row = {
                    "id": fid,
                    "name": f.get("name") or fid,
                    "text": self.engine.feature_text(f, pc.id),
                    "closer": fid not in examined,
                }
                row.update(self._place_open_cost(f, pc))
                places.append(row)
            elif not open_item:
                # Scenery stays on the table after you have looked at it. Examining
                # the arch or the skiff must not wipe the place down to nothing.
                places.append({
                    "id": fid,
                    "name": f.get("name") or fid,
                    "text": self.engine.feature_text(f, pc.id),
                    "closer": False,
                })
        ground = []
        # Only what is lying out — a look, or a closer look at one place, has
        # revealed it. Improvised objects are not loot; they get their own row.
        for e in c.entities.values():
            if e.kind != "object" or e.id in held or e.id not in revealed:
                continue
            if e.data.get("at") != c.current_location or e.data.get("improvised"):
                continue
            ground.append({
                "id": e.id,
                "name": e.name,
                "kind": e.data.get("kind"),
                "found": e.data.get("found") or "",
                "light": int(e.data.get("light", 0) or 0),
                "lit": e.data.get("lit") is not False,
            })

        improvised = []
        for e in c.entities.values():
            if (e.kind != "object" or e.id not in revealed
                    or e.data.get("at") != c.current_location
                    or not e.data.get("improvised")
                    or int(e.data.get("uses", 1) or 0) <= 0):
                continue
            improvised.append({
                "id": e.id, "name": e.name,
                "found": e.data.get("found") or "",
                "uses": int(e.data.get("uses", 1) or 0),
                "abilities": _ability_rows(e.data.get("abilities")),
            })

        threat = bool(scene.get("threat"))
        enemies = []
        if threat:
            known_marks = pc.data.get("known_weak_points") or {}
            if not isinstance(known_marks, dict):
                known_marks = {}
            for e in c.entities.values():
                if not (e.kind == "enemy" and e.alive()
                        and e.data.get("location") == c.current_location):
                    continue
                row = {
                    "id": e.id, "name": e.name, "hp": e.hp, "max_hp": e.max_hp,
                    "ac": e.ac, "to_hit": e.data.get("to_hit", 0),
                    "damage": e.data.get("damage"),
                    "resist": e.data.get("resist") or {},
                    "vuln": e.data.get("vuln") or {},
                    "conditions": e.conditions,
                    "tier": e.data.get("tier") or None,
                    "template": e.data.get("template") or "",
                    "art": e.data.get("art") or "",
                    "text": e.data.get("journal") or "",
                }
                table = e.data.get("attack_table")
                if isinstance(table, list) and table:
                    row["attack_table"] = [
                        {"band": a.get("band"), "name": a.get("name"), "damage": a.get("damage")}
                        for a in table if isinstance(a, dict)
                    ]
                if isinstance(e.data.get("attacks"), list) and e.data["attacks"]:
                    row["attacks"] = [
                        {"id": a.get("id"), "name": a.get("name"), "damage": a.get("damage")}
                        for a in e.data["attacks"] if isinstance(a, dict)
                    ]
                    if isinstance(e.data.get("attack_choice"), dict):
                        row["attack_choice"] = e.data["attack_choice"]
                authored = e.data.get("weak_points") or []
                seen = {
                    str(x) for x in (known_marks.get(e.id) or [])
                    if str(x).strip()
                }
                if isinstance(authored, list) and seen:
                    row["weak_points"] = [
                        {
                            "id": p.get("id"),
                            "name": p.get("name"),
                            "hint": p.get("hint"),
                        }
                        for p in authored
                        if isinstance(p, dict)
                        and str(p.get("id") or p.get("name") or "").strip() in seen
                    ]
                enemies.append(row)

        view = _knowledge_view(c, pc, "player")
        visible = {row.get("id") for row in view.get("facts") or [] if row.get("id")}
        facts = [
            {"kind": f.kind, "text": f.text, "id": f.id}
            for f in c.facts
            if f.id in visible
        ]

        known_places = {str(i) for i in (pc.data.get("known_places") or [])}
        noticed = bool(revealed or seen_places)
        known_facts = {str(fact_id) for fact_id in (view.get("learned") or [])}
        objectives = []
        for name, meta in c.objectives.items():
            when = meta.get("when", "start")
            if when == "noticed" and not noticed:
                continue
            req = str(meta.get("requires_fact") or "").strip()
            if req and req not in known_facts:
                continue
            objectives.append({
                "name": name, "status": meta.get("status", "open"),
                "description": meta.get("description", ""),
            })

        seat_id = getattr(_request_ctx, "seat", None)
        # The omen card is the blow that just landed. A won or lost case has
        # no next blow, so the card must not ride along on the ending.
        if c.status in ("won", "lost"):
            self.last_omen = None
        payload = {
            "ok": True,
            "campaign_id": c.id,
            "status": c.status,
            "scenario": self.scenario.title,
            "scenario_revision": getattr(self, "scenario_revision", None),
            "scenario_id": self.scenario.id,
            "scenario_description": str(self.scenario.description or "").strip(),
            "ruleset": self.scenario.ruleset,
            "seat": seat_id or pc.id,
            "seated": bool(seat_id),
            "party": self._public_party(),
            # The modular UI contract: capabilities and labels, not ruleset names.
            "system": profile,
            "authored": authored,
            "waiting": waiting,
            "roll_continue": roll_continue,
            "provider": "human" if self.session.manual else self.provider.name,
            "gm_mode": "human" if self.session.manual else "ai",
            "location": ({
                "id": loc.id, "name": loc.name, "description": loc.description,
                "target": c.entities[loc.id].data.get("target") if loc.id in c.entities else None,
                "ambience": self._loop_url(loc.ambience),
                "ambience_file": loc.ambience or "",
                "ambience_gain": (
                    float(loc.ambience_gain)
                    if getattr(loc, "ambience_gain", None) is not None else 0.82),
                "ambience_layers": self._ambience_layer_payload(loc),
                "music": self._loop_url(loc.music),
                "music_file": loc.music or "",
                "music_gain": (
                    float(loc.music_gain)
                    if getattr(loc, "music_gain", None) is not None else 0.55),
                "surface": loc.surface or "",
                "footsteps": self._footsteps_url(loc.surface),
                "modifies": dict(loc.modifies or {}),
                # Live climate comes from the place entity (clocks mutate it);
                # fall back to the authored scenario Location when unset.
                "environment": (
                    str((here.data.get("environment") if here is not None else None)
                        or loc.environment or "").strip().lower()
                ),
                "effective_environment": environment.effective_status(
                    str((here.data.get("environment") if here is not None else None)
                        or loc.environment or "").strip().lower(),
                    light_tier,
                    weather=self.engine._environment_weather(here),
                ),
                "weather": self.engine._environment_weather(here) if here is not None else [],
                "light": light_tier,
                "light_reading": self.engine.light_reading(pc.id),
                "exits": [
                    {**{
                        "id": dest.id,
                        # GM screen is omniscient — never "Unknown" for authored exits.
                        "name": (
                            dest.name
                            if (getattr(_request_ctx, "gm", False) or dest.id in known_places)
                            else "Unknown"),
                        "known": (
                            True if getattr(_request_ctx, "gm", False)
                            else dest.id in known_places),
                    }, **self.engine.exit_lock_info(dest.id, pc)}
                    for dest_id in (loc.exits or [])
                    if (dest := (c.entities.get(dest_id) or self.scenario.location(dest_id)))
                ],
            } if loc else None),
            "present": sorted(
                (
                    {
                        "id": e.id,
                        "name": e.name,
                        "portrait": portrait_public_url(str(e.data.get("portrait") or "")),
                    }
                    for e in c.entities.values()
                    if e.kind == "npc" and e.data.get("location") == c.current_location
                    and not (e.id == "the-captain" and self.engine.captain_state(pc.id) not in (None, "here"))
                ),
                key=lambda row: row["name"],
            ),
            "pc": {
                "id": pc.id, "name": pc.name, "hp": pc.hp, "max_hp": pc.max_hp,
                "ac": pc.ac, "sanity": pc.data.get("sanity"),
                "max_sanity": pc.data.get("max_sanity"),
                "ailments": list(pc.data.get("ailments") or []),
                "level": int(pc.data.get("level", 1) or 1),
                "vitals_chosen": bool(pc.data.get("vitals_chosen")),
                "vitals_budget": (vitals_budget(
                    int(pc.data.get("level", 1) or 1),
                    starting=(profile.get("rules") or {}).get("starting_vitals"),
                    per_level=(profile.get("rules") or {}).get("vitals_per_level"),
                ) if profile.get("sheet") == "dice" else None),
                "vitals_per_level": (profile.get("rules") or {}).get("vitals_per_level", VITALS_PER_LEVEL),
                # CoC (and other non-dicebound rulesets) carry a characteristic and
                # skill sheet instead of a dice pool; the phone renders whichever
                # the ruleset has.
                "characteristics": pc.data.get("characteristics") or {},
                "skills": pc.data.get("skills") or {},
                "modifiers": dict(pc.data.get("modifiers") or {}),
                "luck": pc.data.get("luck"),
                "occupation": pc.data.get("occupation") or pc.data.get("background") or "",
                "age": pc.data.get("age"),
                "sex": pc.data.get("sex") or "",
                "residence": pc.data.get("residence") or "",
                "birthplace": pc.data.get("birthplace") or "",
                "magic_points": pc.data.get("magic_points"),
                "max_magic_points": pc.data.get("max_magic_points"),
                "mov": pc.data.get("mov"),
                "build": pc.data.get("build"),
                "damage_bonus": pc.data.get("damage_bonus"),
                "occupation_skills": list(pc.data.get("occupation_skills") or []),
                "weapons": list(pc.data.get("weapons") or []),
                "gear": list(pc.data.get("gear") or []),
                "spending_level": pc.data.get("spending_level") or "",
                "cash": pc.data.get("cash") or "",
                "assets": pc.data.get("assets") or "",
                "backstory": dict(pc.data.get("backstory") or {}),
                "sheet": profile["sheet"],
                "pool": {a: int(pool.get(a, 0)) for a in ATTRS},
                "pool_at_roll": {
                    a: int((pc.data.get("pool_at_roll") or {}).get(a, 0) or 0)
                    for a in ATTRS
                },
                "stats": (
                    dict(pc.data.get("stats") or {})
                    if profile.get("sheet") != "dice"
                    else attribute_points(pc.data.get("dice") or [])
                ),
                "proficiency": pc.data.get("proficiency") or {},
                "dice_chosen": bool(pc.data.get("dice_chosen")),
                "face_points": int(pc.data.get("face_points", 0) or 0),
                "dice_unlocked": int(pc.data.get("dice_unlocked", 2) or 2),
                "conditions": pc.conditions,
                "dead": "dead" in (pc.conditions or []),
                "dice": pc.data.get("dice") or [],
                # The defence reactions offered while an enemy attack is pending,
                # and the attack itself (None when the player is not being struck).
                "reactions": [dict(r) for r in (pc.data.get("reactions") or [])],
                "pending_attack": pc.data.get("pending_attack"),
                # Dicebound ready-slots; other hands panels read family fields below.
                "hands": hands,
                "in_combat": in_combat,
                # D-033: what the table may do now (verb phases, blocked verbs, reason).
                "phase": self.engine.phase(pc.id) if c.ruleset == "dicebound" else None,
                "round": token,
                "combat_round": (
                    self.engine.combat_round(pc.id) if in_combat else 0
                ),
                # Family sheet fields for RHSP You / Pack / Hands / Play panels.
                "actions": dict(pc.data.get("actions") or {}),
                "attributes": dict(pc.data.get("attributes") or {}),
                "abilities": dict(pc.data.get("modifiers") or pc.data.get("abilities") or {}),
                "effort": dict(pc.data.get("effort") or {}),
                "ranks": dict(pc.data.get("ranks") or {}),
                "pools": dict(pc.data.get("pools") or {}),
                "investigative": dict(pc.data.get("investigative") or {}),
                "general": dict(pc.data.get("general") or {}),
                "aspects": list(pc.data.get("aspects") or []),
                "stunts": list(pc.data.get("stunts") or []),
                "traits": list(pc.data.get("traits") or []),
                "powers": list(pc.data.get("powers") or [])
                    if isinstance(pc.data.get("powers"), list)
                    else ([str(pc.data.get("powers"))] if pc.data.get("powers") else []),
                "heritage": str(pc.data.get("heritage") or ""),
                "weapon_group": str(pc.data.get("weapon_group") or ""),
                "background": str(pc.data.get("background") or ""),
                "look": str(pc.data.get("look") or ""),
                "portrait": portrait_public_url(str(pc.data.get("portrait") or "")),
                "stuff": pc.data.get("stuff"),
                "fate_points": pc.data.get("fate_points"),
                "refresh": pc.data.get("refresh"),
                "role": pc.data.get("role") or "",
                "role_label": _quorum_role_label({"role": pc.data.get("role") or ""}),
                "attention": pc.data.get("attention"),
                "refresh_attention": pc.data.get("refresh_attention"),
                "stance": list(pc.data.get("stance") or [])
                    if isinstance(pc.data.get("stance"), list) else [],
                "stress": pc.data.get("stress"),
                "max_stress": pc.data.get("max_stress"),
                "trauma": pc.data.get("trauma"),
                "harm": pc.data.get("harm"),
                "fp": pc.data.get("fp"),
                "physical_stress": pc.data.get("physical_stress"),
                "mental_stress": pc.data.get("mental_stress"),
                "consequences": dict(pc.data.get("consequences") or {})
                    if isinstance(pc.data.get("consequences"), dict) else {},
                "loot": list(pc.data.get("loot") or [])
                    if isinstance(pc.data.get("loot"), list) else [],
                "to_hit": pc.data.get("to_hit"),
                "damage": pc.data.get("damage"),
                "surges": pc.data.get("surges"),
                "max_surges": pc.data.get("max_surges"),
                **{key: pc.data.get(key) for key in (
                    "class", "species", "bab", "saves", "thief_skills", "locations",
                    "willpower", "blood", "humanity",
                )},
                "sheet_chosen": bool(pc.data.get("sheet_chosen", True)),
                "sheet_source": str(pc.data.get("sheet_source") or ""),
                "details": {key: deepcopy(pc.data[key]) for key in CREATION_KEYS
                            if pc.data.get(key) not in (None, "", [], {})},
            },
            "character_choice": self._character_choice(pc),
            "sheet_schema": self._character_options()[0],
            "intro": self.scenario.setup or "",
            "scene": {
                "captain": self.engine.captain_state(pc.id),
                "threat": threat,
                "needs_glance": self.engine.needs_glance(pc.id),
                "exit_locked": self.engine._foes_block_exit(pc),
                # Offered only once he has brought the knife up (when the
                # scenario gates it) and while it is still on his belt.
                "ask_knife": bool(self.engine.knife_state(pc.id)["ask"]),
                # The Brawn route: open only after he has refused the ask
                # (when the scenario gates it). ``knife`` carries the routes.
                "force_knife": bool(self.engine.knife_state(pc.id)["force"]),
                "knife": self.engine.knife_state(pc.id),
                "ask_wait": (
                    self.engine.campaign.current_location == "the-dock"
                    and self.engine.captain_state(pc.id) == "here"
                    and not bool((self.engine.scene(pc.id) or {}).get("captain_waited"))
                ),
                "study_mark": (
                    self.engine.campaign.current_location == "the-dock"
                    and "barrel" in seen_places
                    and "barrel" not in {str(i) for i in (scene.get("marks_seen") or [])}
                    and not self.engine.needs_glance(pc.id)
                ),
                "recall_mark": (
                    "barrel" in {str(i) for i in (scene.get("marks_seen") or [])}
                    and "barrel" not in {str(i) for i in (scene.get("marks_recalled") or [])}
                ),
                "revealed": sorted(revealed),
                "sight": scene.get("sight") or ("all" if revealed else "none"),
            },
            "places": places,
            "ground": ground,
            "tracked": self._tracked(scene, places, ground, improvised, known_places),
            "improvised": improvised,
            "hand": hand,
            "enemies": enemies,
            "objectives": objectives,
            "facts": facts,
            "journal": self.engine.journal_for(pc.id),
            "journal_codex": self.engine.journal_codex(pc.id),
            "transcript": list(self.transcript),
            "last_gate": self.last_gate,
            "last_theater": self.last_theater or self.last_gate,
            "last_incoming": self.last_incoming,
            "last_omen": self.last_omen,
            "last_check": self.last_check,
            "last_shown": None if self._pool_draw_waiting() else self.last_shown,
            "last_attack": self.last_attack,
            "callout": self.last_callout,
            "last_turn_ms": self.last_turn_ms,
            "quorum": self.engine.quorum_snapshot(pc.id) if self.engine.supports_quorum else None,
            "shown": gm_desk.public_show(self),
        }
        sound = self.gm_desk().data.get("sound") or {}
        if payload.get("location"):
            for key in ("ambience", "music"):
                if sound.get(key):
                    payload["location"][key] = self._loop_url(sound[key])
                    payload["location"][f"{key}_file"] = sound[key]
                    if key == "ambience":
                        payload["location"]["ambience_layers"] = []
        self._persist_transcript()
        return payload

    # -- actions (all through the shared interpreter) --
    def _enrich(self, r: dict) -> dict:
        """Add display names the engine doesn't need but the phone transcript does."""
        if r.get("kind") == "use_ability":
            card = next((c for c in self._pc().inventory
                         if isinstance(c, dict) and c.get("id") == r.get("item")), None)
            if card:
                r = {**r, "item_name": card.get("name")}
        return r

    def _item_display(self, ref: str) -> str:
        """Best display name for an item reference (id or name), for a callout."""
        ent = self.engine._world_item(ref)
        if ent is not None:
            return ent.name
        # Fall back to a card the player is, or just was, holding.
        for c in self._pc().inventory:
            if isinstance(c, dict) and (c.get("id") == ref or c.get("name") == ref):
                return c.get("name") or c.get("id")
        return ref or "an item"

    def _entity_name(self, ref: str) -> str:
        """A display name for an entity reference (id or name), for a callout."""
        if not ref:
            return ""
        for e in self.engine.campaign.entities.values():
            if e.id == ref or e.name == ref or e.id.lower() == str(ref).lower():
                return e.name
        return ref

    def _callout_from_results(self, results: list) -> dict | None:
        """Scan a turn's results for the last item the player gained or lost.

        A 'take' is a gain; a 'transfer' to the player is a gain, from the player a
        loss. Returns a small {kind, item, by?} dict for the phone's callout, or None.
        """
        out = None
        pc = self._pc()
        for r in results:
            kind = r.get("kind")
            if kind == "talk" and r.get("granted"):
                out = {"kind": "received",
                       "item": r.get("item") or self._item_display(str(r.get("granted"))),
                       "by": r.get("who")}
            elif kind == "take":
                if not r.get("ok", True) or r.get("rejected"):
                    continue
                out = {"kind": "received",
                       "item": r.get("name") or self._item_display(r.get("item", ""))}
            elif kind == "transfer":
                if not r.get("ok", True):
                    continue
                to, frm = r.get("to"), r.get("from")
                name = self._item_display(r.get("item", ""))
                if to in ("pc", pc.id):
                    out = {"kind": "received", "item": name,
                           "by": self._entity_name(frm)}
                elif frm in ("pc", pc.id):
                    out = {"kind": "lost", "item": name,
                           "by": self._entity_name(to)}
        return out

    def _split_dialogue(self, narration: str, player_text: str = "",
                        speaker_hint: str = "") -> tuple[str, list]:
        """Pull NPC speech out of narration into {who, text} bubbles.

        A dialogue segment reads ``Name: "speech"`` and names an NPC; the rest
        stays prose. The player's own words are never a bubble, even when the
        model writes them as ``The Skiffman: "Please?"``. A quote keeps the
        speaker already established in the paragraph, and a line the engine
        attributes (``speaker_hint``) or a lone NPC who is here ("his hand…")
        is his as well. Surrounding narration stays.
        """
        text = narration or ""
        pc = self._pc()
        pc_key = pc.name.strip().lower()
        roster = []
        for n in self.scenario.npcs.values():
            nm = n.name.strip()
            key = nm.lower()
            roster.append((key, key.split()[-1], nm))
        hint = self._canonical_speaker(speaker_hint, roster)
        present = self._present_roster()
        present_names = {p[2] for p in present}
        if hint:
            present_names.add(hint)
        full_re = re.compile(
            r'^\s*([A-Z][\w.\'\-]+(?:\s+[A-Z][\w.\'\-]+){0,3})\s*:\s*["“](.+?)["”]\s*$')
        inline_re = re.compile(
            r'(?<=\.)\s*([A-Z][\w.\'\-]+(?:\s+[A-Z][\w.\'\-]+){0,3})\s*:\s*["“](.+?)["”]\s*$')
        # Two labelled lines run together on one line would read as one quote
        # spanning ``" The Skiffman: "``. Give each label its own line.
        text = re.sub(
            r'(?<=["”.!?])[ \t]+(?=[A-Z][\w.\'\-]+(?:\s+[A-Z][\w.\'\-]+){0,3}\s*:\s*["“])',
            "\n", text)
        bubbles = []
        prose_lines = []
        for raw in text.split("\n"):
            lead, who_raw, quote = self._peel_dialogue(raw, full_re, inline_re)
            if who_raw:
                who_key = who_raw.lower()
                disp = None
                for key, last, full in roster:
                    if who_key == key or who_key == last or last in who_key:
                        disp = full
                        break
                if disp and who_key != pc_key:
                    if self._is_player_line(quote, player_text):
                        # The model echoed the ask as his line. Drop it.
                        continue
                    if disp not in present_names:
                        # Gone from this place — do not keep speaking as them.
                        prose_lines.append(raw)
                        continue
                    if lead:
                        prose_lines.append(lead)
                    bubbles.append({"who": disp, "text": quote})
                    continue
            prose_lines.append(raw)
        prose = "\n".join(prose_lines).strip()
        prose, extra = self._lift_quoted_speech(
            prose, roster, pc_key, player_text=player_text, speaker_hint=hint,
            present=present)
        bubbles.extend(extra)
        bubbles = self._merge_bubbles(self._ground_npc_bubbles(bubbles))
        if bubbles:
            prose = self._drop_silence_claims(prose)
        return prose, bubbles

    @staticmethod
    def _merge_bubbles(bubbles: list) -> list:
        """One speaker's consecutive lines are one reply, not a stack of cards."""
        out: list = []
        for bubble in bubbles:
            if out and out[-1].get("who") == bubble.get("who"):
                out[-1] = {**out[-1], "text": f"{out[-1]['text']} {bubble['text']}".strip()}
            else:
                out.append(dict(bubble))
        return out

    @staticmethod
    def _drop_silence_claims(prose: str) -> str:
        """Prose that says the NPC is silent cannot sit above his spoken reply."""
        silent = re.compile(
            r"\b(?:says|said|offers|offered|gives|gave) nothing\b|"
            r"\bnor does (?:he|she|they) (?:offer|say|speak|answer)\b|"
            r"\b(?:does|did|will) not (?:answer|reply|respond|speak|say a word)\b|"
            r"\boffers? no (?:answer|reply|more|word)\b|"
            r"\bwithout a word\b",
            re.IGNORECASE)
        out = []
        for para in (prose or "").split("\n"):
            kept = [s for s in re.split(r"(?<=[.!?])\s+", para) if s and not silent.search(s)]
            out.append(" ".join(kept))
        return "\n".join(out).strip()

    def _npc_id_for_name(self, name: str) -> str | None:
        want = (name or "").strip().lower()
        if not want:
            return None
        for n in self.scenario.npcs.values():
            full = n.name.strip().lower()
            if want == full or want == full.split()[-1] or full.split()[-1] in want:
                return n.id
        for e in self.engine.campaign.entities.values():
            if e.kind != "npc":
                continue
            full = (e.name or "").strip().lower()
            if want == full or want == full.split()[-1]:
                return e.id
        return None

    def _ground_npc_bubbles(self, bubbles: list) -> list:
        """Post-check: each NPC line must stay inside their Mnestic/graph ceiling."""
        if not bubbles:
            return bubbles
        from .graph import ground_npc_speech
        mirror = getattr(getattr(self.engine, "store", None), "mirror", None)
        out = []
        for bubble in bubbles:
            who = str(bubble.get("who") or "")
            text = str(bubble.get("text") or "")
            npc_id = self._npc_id_for_name(who)
            if npc_id:
                text = ground_npc_speech(
                    self.engine.campaign, text, npc_id, mirror=mirror)
            if text.strip():
                out.append({"who": who, "text": text})
        return out

    def _present_roster(self) -> list:
        """NPCs standing here, as (full key, last word, display name)."""
        c = self.engine.campaign
        pc = self._pc()
        rows = []
        for e in c.entities.values():
            if e.kind != "npc" or e.data.get("location") != c.current_location:
                continue
            if e.id == "the-captain" and self.engine.captain_state(pc.id) not in (None, "here"):
                continue
            nm = (e.name or "").strip()
            if not nm:
                continue
            key = nm.lower()
            rows.append((key, key.split()[-1], nm))
        return rows

    def _canonical_speaker(self, hint: str, roster: list) -> str | None:
        if not hint or not str(hint).strip():
            return None
        key = str(hint).strip().lower()
        for full_key, last, full in roster:
            if key == full_key or key == last or key == full.lower():
                return full
        return str(hint).strip()

    def _lift_quoted_speech(self, prose: str, roster: list, pc_key: str,
                            player_text: str = "", speaker_hint: str | None = None,
                            present: list | None = None) -> tuple[str, list]:
        """Pull quotes out of prose when a present NPC is the one speaking.

        The labelled form ``Name: "line"`` is handled first. Models also bury
        two speeches in one paragraph — the name up front, then a later quote
        with no new speaker. That second quote is still his. ``His hand stays
        on the blade. "…"`` belongs to the NPC who is here. A quote that is
        the player's own line is not a bubble.
        """
        quote_re = re.compile(r'["“”„‟]([^"“”„‟]+)["“”„‟]')
        bare_name = re.compile(
            r"[A-Z][\w.'’\-]+(?:\s+[A-Z][\w.'’\-]+){0,3}")
        present = present or []
        allowed = {p[2] for p in present}
        if speaker_hint:
            allowed.add(speaker_hint)
        bubbles = []
        paragraphs = []
        for para in (prose or "").split("\n"):
            speaker = None
            pieces = []
            pos = 0
            for m in quote_re.finditer(para):
                before = para[pos:m.start()]
                quote = m.group(1).strip()
                if self._is_inscription(before):
                    pieces.append(para[pos:m.end()])
                    speaker = None
                    pos = m.end()
                    continue
                if self._is_player_line(quote, player_text):
                    named = self._speaker_before(before, roster, pc_key)
                    if named:
                        speaker = named
                    lead = re.sub(r"[:]\s*$", "", before).rstrip()
                    if lead and not bare_name.fullmatch(lead.strip()):
                        pieces.append(lead + " ")
                    pos = m.end()
                    continue
                who = self._speaker_before(before, roster, pc_key)
                if (who is None and speaker and not self._player_cue(before)
                        and self._speaker_before(before, roster, "") is None):
                    who = speaker
                if (who is None and speaker_hint and not self._player_cue(before)):
                    who = speaker_hint
                if (who is None and len(present) == 1 and self._pronoun_lead(before)
                        and not self._player_cue(before)):
                    who = present[0][2]
                if who and who.strip().lower() != pc_key and who in allowed:
                    lead = re.sub(r"[:]\s*$", "", before).rstrip()
                    if lead:
                        pieces.append(lead + " ")
                    bubbles.append({"who": who, "text": quote})
                    speaker = who
                else:
                    pieces.append(para[pos:m.end()])
                    speaker = None
                pos = m.end()
            pieces.append(para[pos:])
            paragraphs.append(re.sub(r"[ \t]{2,}", " ", "".join(pieces)).strip())
        prose = "\n".join(paragraphs).strip()
        prose = self._drop_dangling_speech(prose)
        return prose, bubbles

    @staticmethod
    def _is_player_line(quote: str, player_text: str) -> bool:
        """True when the quote is the player's utterance, not an NPC's sentence."""
        def norm(text: str) -> str:
            s = (text or "").strip().lower().strip("\"'“”„‟«»")
            s = re.sub(r"[^\w\s]", "", s)
            return re.sub(r"\s+", " ", s).strip()

        q, p = norm(quote), norm(player_text)
        return bool(q and p and q == p)

    @staticmethod
    def _player_cue(text: str) -> bool:
        """The player is the one speaking. "You'd think" is not a cue."""
        return bool(re.search(
            r"\byou\b(?:\s+\w+){0,4}\s+(?:say|says|said|ask|asks|asked|whisper|"
            r"whispers|tell|tells|mutter|mutters|call|calls|shout|shouts)\b",
            text or "", re.IGNORECASE))

    @staticmethod
    def _pronoun_lead(text: str) -> bool:
        return bool(re.search(r"\b(?:he|his|him|she|her|they|their)\b", text or "", re.IGNORECASE))

    @staticmethod
    def _is_inscription(before: str) -> bool:
        """A sign or letter, not someone talking.

        Bare ``word`` / ``words`` is too broad (\"the word tasting like ash\"
        is speech cueing, not ink on a page).
        """
        return bool(re.search(
            r"\b(?:marked|reads|read|written|inscribed|labeled|labelled|"
            r"letter|page|note|scrap|ink|paper|vellum)\b|"
            r"\b(?:the|these|those)\s+words\b|"
            r"\bwords?\s+(?:on|upon|across|read|written|say|said|are)\b",
            before or "", re.IGNORECASE))

    def _strip_invented_speech(self, text: str) -> str:
        """Drop labelled NPC lines from page/place theater (quotes are ink, not chat)."""
        if not text:
            return ""
        roster = []
        for n in self.scenario.npcs.values():
            nm = (n.name or "").strip()
            if nm:
                roster.append(nm)
        if not roster:
            return text
        names = "|".join(re.escape(n) for n in sorted(roster, key=len, reverse=True))
        labelled = re.compile(
            rf'(?:^|\n)\s*(?:{names})\s*:\s*["“].*?["”]\s*(?=\n|$)',
            re.IGNORECASE | re.DOTALL)
        cleaned = labelled.sub("\n", text)
        return re.sub(r"\n{3,}", "\n\n", cleaned).strip()

    @staticmethod
    def _drop_dangling_speech(prose: str) -> str:
        """A quote that moved into a bubble should not leave 'he mutters.' behind."""
        kept = []
        for sentence in re.split(r"(?<=[.!?])\s+", prose or ""):
            bare = sentence.strip()
            if re.fullmatch(
                    r"(?:he|she|they)\s+(?:mutters?|says?|said|whispers?|warns?|"
                    r"asks?|replies|replied|calls|called|shouts)\s*[,.]?",
                    bare, flags=re.IGNORECASE):
                continue
            if bare:
                kept.append(bare)
        return " ".join(kept)

    def _speaker_before(self, before: str, roster: list, pc_key: str):
        """The NPC named closest to the end of ``before``, unless the player is speaking."""
        low = (before or "").lower()
        if not low.strip():
            return None
        you = None
        # "You'd think" is not the player speaking. Only a speech cue is.
        for m in re.finditer(
                r"\byou\b(?:\s+\w+){0,4}\s+(?:say|says|said|ask|asks|asked|whisper|"
                r"whispers|tell|tells|mutter|mutters|call|calls|shout|shouts)\b",
                low):
            you = m
        best = None
        best_at = -1
        for key, last, full in roster:
            if full.strip().lower() == pc_key:
                continue
            for token in (key, last):
                if len(token) < 3:
                    continue
                for m in re.finditer(rf"\b{re.escape(token)}\b", low):
                    if m.end() > best_at:
                        best_at = m.end()
                        best = full
        if you is not None and you.end() > best_at:
            return None
        return best

    @staticmethod
    def _peel_dialogue(raw: str, full_re, inline_re):
        """Return (leading_prose, speaker, quote) for one line, or (raw, None, None)."""
        m = full_re.match(raw)
        if m:
            return "", m.group(1).strip(), m.group(2).strip()
        m = inline_re.search(raw)
        if m:
            return raw[:m.start(1)].strip(), m.group(1).strip(), m.group(2).strip()
        return raw, None, None

    def _record_speech(self, result: dict, player_text: str = "") -> None:
        """The scene stays prose. A quote in it is the NPC's dialogue card.

        The player's own words are not that card. Authoritative engine talk
        (knife/plea/stay) still lands as system/npc lines. Performed talk leaves
        speech to the GM narration already on the transcript.
        """
        if result.get("perform") or not str(result.get("text") or "").strip():
            # Attach talk meta to the latest GM beat so journal/facts still track.
            for e in reversed(self.transcript):
                if e.get("role") in ("gm", "npc"):
                    e["meta"] = e.get("meta") or result
                    break
            return
        text = describe_result(result)
        if not text:
            return
        who = str(result.get("who") or "").strip()
        # A resolved check is narration for the result card. A quote is still
        # something they said. Splitting one quote into a system sentence, an
        # NPC bubble, and the engine text printed the same success four times.
        quoted = '"' in text or "“" in text
        if isinstance(result.get("gate"), dict) and not quoted:
            who = ""
        entry = {"role": "npc" if who else "gm", "text": text, "meta": result}
        if who:
            entry["who"] = who
        self.transcript.append(entry)

    def _narrate_engine_results(self, results: list, player_cue: str = "") -> str:
        """Ask the DM to speak a consequence the engine already resolved."""
        sess = getattr(self, "session", None)
        gm = getattr(sess, "gm", None) if sess is not None else None
        if gm is None or getattr(sess, "manual", False):
            return ""
        from .gm import resolve_voice
        from .session import _consequence
        voice, _src = resolve_voice(getattr(self, "scenario", None))
        prompt = _consequence(results, [], voice=voice)
        if player_cue:
            prompt = f"The player: {player_cue}\n\n{prompt}"
        try:
            follow = gm.turn(prompt, log_player=False, phase="narrate")
        except Exception:
            return ""
        return self._address_by_name((follow.narration or "").strip())

    @staticmethod
    def _narration_touches_page(spoken: str, page: str) -> bool:
        """True when the DM's line seems to use the page, not a generic filler."""
        if not spoken or not page:
            return False
        stop = {
            "the", "and", "that", "this", "with", "from", "have", "will", "your",
            "you", "for", "not", "are", "was", "were", "into", "onto", "then",
            "than", "them", "they", "what", "when", "where", "which", "while",
        }
        words = [
            w for w in re.findall(r"[A-Za-z']{4,}", page.lower())
            if w not in stop
        ]
        if not words:
            return len(spoken) > 80
        hit = sum(1 for w in words if w in spoken.lower())
        return hit >= max(2, min(5, len(set(words)) // 4))

    @staticmethod
    def _result_facts(result: dict) -> str:
        """Authored / engine lines the DM must ground a beat in."""
        bits = []
        for key in ("name", "description", "note", "text", "line", "woke", "effect", "clock"):
            bit = str(result.get(key) or "").strip()
            if bit:
                bits.append(bit)
        return "\n".join(bits)

    def _scene_theater(self, results: list, player_cue: str = "") -> str:
        """Gothic DM prose for engine beats; authored text is knowledge, not the dump."""
        batch = [r for r in results if r and not r.get("stayed")]
        if not batch:
            return ""
        spoken = self._narrate_engine_results(batch, player_cue)
        facts = "\n".join(self._result_facts(r) for r in batch).strip()
        if spoken and self._narration_touches_page(spoken, facts):
            return spoken
        bits = []
        for r in batch:
            if r.get("kind") == "read":
                page = str(r.get("text") or r.get("note") or "").strip()
                name = str(r.get("name") or r.get("item") or "the page").strip()
                bits.append(f"You read {name}.\n\n{page}" if page else describe_result(r))
            else:
                line = describe_result(r)
                if line:
                    bits.append(line)
        return "\n\n".join(b for b in bits if b).strip()

    @staticmethod
    def _page_fields(result: dict) -> tuple[str, str]:
        """Authoritative document body + display name for a read result."""
        page = str(result.get("text") or result.get("note") or "").strip()
        name = str(result.get("name") or result.get("item") or "Document").strip()
        return page, name

    @staticmethod
    def _strip_page_echo(narration: str, page: str) -> str:
        """Drop framing sentences that are really the letter pasted back in."""
        if not narration or not page:
            return narration or ""
        page_norm = re.sub(r"\s+", " ", page.lower())
        page_norm = re.sub(r"[^\w\s]", "", page_norm)
        kept = []
        for sentence in re.split(r"(?<=[.!?])\s+", narration):
            bare = sentence.strip()
            if not bare:
                continue
            snip = re.sub(r"\s+", " ", bare.lower())
            snip = re.sub(r"[^\w\s]", "", snip)
            if len(snip) >= 18 and snip in page_norm:
                continue
            words = [w for w in snip.split() if len(w) > 3]
            if len(words) >= 4:
                hits = sum(1 for w in words if w in page_norm)
                if hits >= max(3, int(len(words) * 0.65)):
                    continue
            kept.append(bare)
        return " ".join(kept).strip()

    def _with_page(self, entry: dict, results: list) -> dict:
        """Attach the engine page so the UI can show ink apart from framing."""
        for r in results or []:
            if str(r.get("kind") or "") != "read":
                continue
            page, name = self._page_fields(r)
            if not page:
                continue
            entry["page"] = page
            entry["page_name"] = name
            entry["text"] = self._strip_page_echo(entry.get("text") or "", page)
            break
        return entry

    def _speak_theater(self, results: list, player_cue: str = "",
                       meta: dict | None = None) -> None:
        """Put one GM theater line on the transcript for resolved engine beats."""
        theater = self._scene_theater(results, player_cue)
        if not theater:
            # Still surface the page when the model stays silent on a read.
            page_only = {"role": "gm", "text": ""}
            if meta is not None:
                page_only["meta"] = meta
            elif len(results) == 1:
                page_only["meta"] = results[0]
            page_only = self._with_page(page_only, results)
            if page_only.get("page"):
                self.transcript.append(page_only)
            return
        kinds = {str(r.get("kind") or "") for r in results if r}
        # Letter / place-clock ink stays prose. Arrival and look-around speech
        # still belongs in dialogue bubbles when someone here is talking.
        ink = bool(kinds & {"read", "clock"})
        if ink:
            theater = self._strip_invented_speech(theater)
        if not theater and not any(r.get("kind") == "read" for r in results):
            return
        if ink:
            entry = {"role": "gm", "text": theater or ""}
        else:
            prose, bubbles = self._split_dialogue(theater)
            entry = {"role": "gm", "text": prose, "bubbles": bubbles}
        if meta is not None:
            entry["meta"] = self._resolve_result_sfx(meta)
        elif len(results) == 1:
            entry["meta"] = self._resolve_result_sfx(results[0])
        entry = self._with_page(entry, results)
        if not (entry.get("text") or "").strip() and not entry.get("page"):
            return
        # Same place-teaching as /api/turn: if theater prose names a way out,
        # grow known_places + perception edges (glance/look/move used to skip this).
        spoken_bits = " ".join(
            part for part in (
                entry.get("text") or "",
                entry.get("page") or "",
                *(str(b.get("text") or "") for b in (entry.get("bubbles") or [])
                  if isinstance(b, dict)),
            ) if part
        )
        if spoken_bits.strip():
            try:
                self.engine.learn_places_mentioned(self._pc().id, spoken_bits)
            except EngineError:
                pass
        self.transcript.append(entry)

    def _speak_clock_beat(self, result: dict, *, spoken: str = "") -> None:
        """Narrate an authored place-clock line; skip if the DM already covered it."""
        clock = str(result.get("clock") or "").strip()
        if not clock:
            return
        if spoken and self._narration_touches_page(spoken, clock):
            return
        beat = {"kind": "clock", "line": clock, "note": clock, "name": "the place"}
        self._speak_theater([beat], "The place stirs.", meta=beat)

    def _address_by_name(self, text: str) -> str:
        """The model sometimes speaks the actor id. The player is you."""
        if not text:
            return ""
        text = re.sub(r"\bpc's\b", "your", text, flags=re.IGNORECASE)
        return re.sub(r"\bpc\b", "you", text, flags=re.IGNORECASE)

    def _place_open_cost(self, feature: dict, pc) -> dict:
        """UI fields for an examine gate: tool, pool spend, and affordability."""
        if not isinstance(feature, dict):
            return {}
        if str(feature.get("id") or "") in {
            str(i) for i in ((self.engine.scene(pc.id) or {}).get("examined") or [])
        }:
            return {}
        cost = {str(k): int(v) for k, v in (feature.get("cost") or {}).items()} \
            if isinstance(feature.get("cost"), dict) else {}
        need_item = str(feature.get("requires_item") or "").strip()
        check = feature.get("check") if isinstance(feature.get("check"), dict) else None
        if not cost and not need_item and not check:
            return {}
        info: dict = {}
        if cost:
            info["cost"] = cost
            pool = dict(pc.data.get("pool") or {})
            info["affordable"] = not affordability_gaps(pool, cost)
        else:
            info["affordable"] = True
        if need_item:
            info["requires_item"] = need_item
            tool = self.engine.campaign.entities.get(need_item)
            info["requires_name"] = tool.name if tool is not None else need_item
            if not self.engine.has_item(pc.id, need_item):
                info["affordable"] = False
        if check:
            ability = str(check.get("ability") or "").strip()
            if ability:
                info["ability"] = ability
        # Hint the phone/Studio can print under the button.
        bits = []
        if info.get("requires_name"):
            bits.append(str(info["requires_name"]))
        for attr, n in cost.items():
            bits.append(f"{attr} {n}")
        if bits:
            info["hint"] = " · ".join(bits)
        return info

    def _tracked(self, scene: dict, places: list, ground: list,
                 improvised: list, known_places: set) -> list:
        """Labels for what a reply has already named. Not a menu of actions."""
        noted = {str(i) for i in (scene.get("noted") or [])}
        rows = []
        for place in places:
            if str(place.get("id") or "") in noted:
                rows.append({"id": place["id"], "name": place["name"], "kind": "place"})
        for item in (*ground, *improvised):
            if str(item.get("id") or "") in noted:
                rows.append({"id": item["id"], "name": item["name"], "kind": "item"})
        loc = self.engine.campaign.entities.get(self.engine.campaign.current_location or "")
        for dest_id in ((loc.data.get("exits") or []) if loc is not None else []):
            if dest_id not in known_places:
                continue
            dest = self.engine.campaign.entities.get(dest_id)
            if dest is None:
                continue
            rows.append({"id": dest.id, "name": dest.name, "kind": "way"})
        return rows

    def _notice(self, results: list, prose: str = "") -> None:
        """Remember what this reply actually said, so the table can label it."""
        ids = []
        bits = [prose or ""]
        for result in results or []:
            bits.append(str(result.get("note") or ""))
            bits.append(str(result.get("text") or ""))
            bits.append(describe_result(result))
            kind = result.get("kind")
            if kind == "examine" and result.get("feature"):
                ids.append(result["feature"])
            if kind == "look":
                ids.extend(result.get("found_places") or [])
            ids.extend(result.get("found") or [])
            if kind == "take" and result.get("item"):
                ids.append(result["item"])
        self.engine.remember(self._pc().id, ids)
        self.engine.note_mentions(self._pc().id, " ".join(bits))

    def _campaign_family(self) -> str:
        if self.engine.supports_quorum:
            return "quorum"
        ruleset = getattr(self.engine.campaign, "ruleset", "") or ""
        return str(profile_for(ruleset, runtime_spec=self.engine.runtime_spec).get("family") or ruleset or "")

    def _remember_theater(self, result: dict) -> None:
        """Store a family theater envelope; keep last_gate as the d20/legacy alias."""
        family = self._campaign_family()
        theater = theater_from_result(result, family=family)
        if not theater and result.get("gate"):
            theater = theater_from_result({"gate": result["gate"], "sfx": result.get("sfx")},
                                         family=family or "dicebound")
        if not theater:
            return
        note = result.get("note") or result.get("text") or ""
        if note and not theater.get("note"):
            theater["note"] = note
        enriched = self._resolve_result_sfx({"gate": theater, "sfx": result.get("sfx") or theater.get("sfx")})
        if enriched.get("sfx"):
            theater["sfx"] = enriched["sfx"]
        theater["event_id"] = secrets.token_hex(8)
        self.last_theater = theater
        # Dicebound / d20 clients still read last_gate.
        self.last_gate = as_gate_alias(theater)

    def _remember_incoming(self, pending: dict | None) -> None:
        """Queue the enemy counter d20 for theater after the player's blow."""
        if not pending:
            self.last_incoming = None
            return
        pool = dict((self._pc().data.get("pool") or {}))
        env = from_incoming(
            pending, family=self._campaign_family() or "dicebound", pool=pool,
        )
        if env:
            env["event_id"] = secrets.token_hex(8)
        self.last_incoming = env

    def _remember_gate(self, result: dict) -> None:
        # Prefer the family theater adapter; fall back to raw gate only.
        if result.get("gate") or result.get("kind") in ("check", "attack", "quorum_move"):
            self._remember_theater(result)
            return
        gate = result.get("gate")
        if not gate:
            return
        enriched = self._resolve_result_sfx({"gate": gate, "sfx": result.get("sfx")})
        gate = dict(enriched.get("gate") or gate)
        note = result.get("note") or result.get("text") or ""
        if note:
            gate["note"] = note
        if enriched.get("sfx"):
            gate["sfx"] = enriched["sfx"]
        self.last_gate = gate
        self.last_theater = dict(gate)

    def _kernel_panel(self, pc) -> dict | None:
        if getattr(self.engine, "procedure_doc", None) is not None:
            from .procedure_play import panel
            return panel(self.engine, pc)
        spec = self.engine.kernel_spec
        if spec is None:
            return None
        available = self.engine.kernel_actor_available(pc.id)
        state_ok = kernels.valid_actor_state(spec, pc.data)
        balances = pc.data["kernel_resources"] if state_ok else {}
        hand = pc.data.get("kernel_hand", []) if state_ok else []
        targets = self.engine.kernel_targets(pc.id) if available else []
        actions = []
        for action in kernels.actions(spec):
            choices = targets if action["target"] == "actor" else []
            if not available:
                reason = "Actor unavailable"
            else:
                reason = kernels.cost_block(action, balances, hand)
                if not reason and action["target"] == "actor" and not choices:
                    reason = "No available target"
            row = {key: action[key] for key in ("id", "label", "cost", "target")}
            row.update(targets=choices, blocked=reason)
            if "card" in action:
                row.update({key: action[key] for key in ("card", "icon", "icon_cost")})
            if "outcomes" in (roll := action.get("roll", {})):
                row["roll"] = {"sides": roll["sides"], "outcomes": [
                    {key: band[key] for key in ("id", "label", "min", "max")}
                    for band in roll["outcomes"]
                ]}
            actions.append(row)
        panel = {"resources": [{**row, "current": balances.get(row["id"], 0)}
                               for row in spec["resources"]], "actions": actions}
        if "tracks" in spec:
            levels = pc.data["kernel_tracks"] if state_ok else {}
            panel["tracks"] = [
                {**row, "current": levels.get(row["id"], 0),
                 **({"filled": levels.get(row["id"], 0) == row["maximum"]}
                    if row["kind"] == "clock" else {})}
                for row in spec["tracks"]
            ]
        if struggle := spec.get("card_struggle"):
            cards = {card["id"]: card for card in struggle["cards"]}
            panel["icons"] = struggle["icons"]
            panel["hand"] = [
                {**{key: cards[cid][key] for key in ("id", "label", "icons")},
                 "plays": [play["id"] for play in cards[cid]["plays"]]}
                for cid in hand
            ]
        pending = ((self.engine.campaign.procedure_state or {}).get("pending")
                   if isinstance(self.engine.campaign.procedure_state, dict) else None)
        from .procedure_play import _waiting
        panel["waiting"] = _waiting(pending, pc.id) if pending else ""
        return panel

    def _answered(self, spec: dict) -> tuple[bool, str | None] | None:
        """A command id this table already settled, or None if it still has to run."""
        try:
            prior = replay_seated(self.engine, spec)
            if prior is None:
                from .session import _replay_host_settled
                prior = _replay_host_settled(self.engine, spec)
        except EngineError as exc:
            return False, str(exc)
        if prior is None:
            return None
        return True, None

    def run_act(self, body: dict, *, player_only: bool = False) -> tuple[bool, str | None, dict]:
        """Engine-backed panel act: chip → execute_action → theater → transcript.

        Actor binding (P3 / D-014b): a claimed seat always acts as that party id.
        Client-supplied ``actor`` is ignored while seated. Unseated host/GM
        tooling and unit tests may still name an actor explicitly.
        """
        spec = dict(body or {})
        act_type = str(spec.get("type") or "").strip()
        if act_type == "continue_roll":
            return self._continue_parked_roll(player_only=player_only)
        if not act_type:
            return False, "an act type is required", self.state_payload()
        if act_type == "advance_turn" or (
            act_type == "kernel_action" and spec.get("action") == "end-turn"
        ):
            if getattr(self.engine, "procedure_doc", None) is None:
                return False, "Use an action from this ruleset", self.state_payload()
            command = {"type": "advance_turn"}
            command_id = spec.get("command_id")
            if isinstance(command_id, str) and command_id:
                command["command_id"] = command_id
            answered = self._answered(command)
            if answered is not None:
                return answered[0], answered[1], self.state_payload()
            try:
                result = execute_action(command, self.engine)
            except EngineError as exc:
                return False, str(exc), self.state_payload()
            public = {key: value for key, value in result.items() if key not in kernels.STATE_FIELDS}
            self.transcript.append({"role": "system", "text": describe_result(public), "meta": public})
            return True, None, self.state_payload()
        if act_type == "kernel_action":
            # Never accept an actor or result supplied by the client.
            command = {"type": act_type, "actor": self._actor(), "action": spec.get("action")}
            if "target" in spec:
                command["target"] = spec.get("target")
            command_id = spec.get("command_id")
            if isinstance(command_id, str) and command_id:
                command["command_id"] = command_id
            answered = self._answered(command)
            if answered is not None:
                return answered[0], answered[1], self.state_payload()
            try:
                result = execute_action(command, self.engine)
            except EngineError as exc:
                return False, str(exc), self.state_payload()
            public = {key: value for key, value in result.items() if key not in kernels.STATE_FIELDS}
            self.transcript.append({"role": "system", "text": describe_result(public), "meta": public})
            return True, None, self.state_payload()
        if self.engine.runtime_host == kernels.HOST or (
            getattr(self.engine, "procedure_doc", None) is not None
            and getattr(self.engine, "_check_spec", None) is None
        ):
            return False, "Use an action from this ruleset", self.state_payload()
        family = self._campaign_family()
        claimed_seat = getattr(_request_ctx, "seat", None)
        if player_only:
            fields = {
                "check": {"ability", "difficulty", "purpose", "dc", "invokes"},
                "attack": {"target"},
                "challenge": {"warrant"},
                "retrieve": set(),
                "seal": set(),
                "pass": set(),
                "extinguish": {"item"},
                "relight": {"item"},
            }.get(act_type)
            if fields is None:
                return False, "this move is unavailable to a guest", self.state_payload()
            spec = {"type": act_type, **{key: spec[key] for key in fields if key in spec}}
            if act_type == "check":
                if not isinstance(spec.get("ability"), str) or not spec["ability"].strip():
                    return False, "a check needs an ability", self.state_payload()
                if family == "brp":
                    spec = {"type": "check", "ability": spec["ability"], "difficulty": "regular"}
                elif family == "fate":
                    purpose = spec.get("purpose")
                    spec = {"type": "check", "ability": spec["ability"], "dc": 0}
                    if purpose in ("create", "overcome", "attack", "defend", "invoke"):
                        spec["purpose"] = purpose
                    if purpose == "invoke":
                        spec["invokes"] = 1
                else:
                    tuned = profile_for(self.engine.campaign.ruleset).get("rules") or {}
                    spec = {"type": "check", "ability": spec["ability"],
                            "dc": int(tuned.get("dc_medium") or 15)}
            if act_type == "attack":
                target = self.engine.campaign.entity(str(spec.get("target") or ""))
                if target is None or target.kind != "enemy":
                    return False, "choose a hostile target", self.state_payload()
            if act_type == "challenge" and not isinstance(spec.get("warrant"), str):
                return False, "choose a warrant", self.state_payload()
            spec["actor"] = self._actor()
        elif claimed_seat:
            # Shared join token (no guest scope) still must not spoof another seat.
            spec["actor"] = claimed_seat
        else:
            # Host/GM exception: unseated tooling may direct a named party id.
            spec["actor"] = spec.get("actor") or self._actor()

        # Fate invoke spend: decrement fate points before the check.
        invokes = int(spec.get("invokes") or 0)
        purpose = str(spec.get("purpose") or "").lower()
        invoke_check = act_type == "check" and family in ("fate",) and (
            invokes > 0 or purpose.startswith("invoke"))
        if invoke_check and invokes <= 0:
            spec["invokes"] = 1
            invokes = 1
        pinned_costs = bool((getattr(self.engine, "_check_spec", None) or {}).get("costs"))
        spend_fate = invoke_check and not pinned_costs

        # Ember/d20 checks need a DC when the chip only names an ability.
        if act_type == "check" and family in ("ember", "d20", "fifth", "osr", "tiny"):
            if spec.get("dc") is None and not spec.get("difficulty"):
                tuned = profile_for(self.engine.campaign.ruleset).get("rules") or {}
                spec["difficulty"] = "medium"
                spec["dc"] = int(tuned.get("dc_medium") or 15)

        # A retry of a settled command must not spend fate or append the turn again.
        answered = self._answered(spec)
        if answered is not None:
            return answered[0], answered[1], self.state_payload()

        if spend_fate:
            pc = self._pc()
            fp = int(pc.data.get("fate_points") or 0)
            if fp < invokes:
                return False, f"need {invokes} fate point(s) (have {fp})", self.state_payload()
            pc.data["fate_points"] = fp - invokes
            self.engine._save()

        try:
            r = execute_action(spec, self.engine)
            r = self._enrich(r)
        except EngineError as e:
            # Refund fate points if the check never ran.
            if spend_fate:
                pc = self._pc()
                pc.data["fate_points"] = int(pc.data.get("fate_points") or 0) + invokes
                self.engine._save()
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e), self.state_payload()

        if r.get("status") == "waiting_roll":
            if act_type == "roll_round":
                self.last_roll_prior_token = int(self._pc().data.get("round_token") or 0)
                self.last_shown = None
            self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
            return True, None, self.state_payload()
        self._present_finished_command(spec, r)
        return True, None, self.state_payload()

    def _pool_draw_waiting(self) -> bool:
        pending = ((self.engine.campaign.procedure_state or {}).get("pending")
                   if isinstance(self.engine.campaign.procedure_state, dict) else None)
        if not isinstance(pending, dict) or pending.get("kind") != "waiting_roll":
            return False
        spec = pending.get("spec") if isinstance(pending.get("spec"), dict) else {}
        return pending.get("route") == "roll_round" or spec.get("type") == "roll_round"

    def _hold_live_rolls(self) -> None:
        """Live play stops on the parked draw until the acting seat continues."""
        self.engine.stop_at_roll_pause = True
        session_engine = getattr(self.session, "engine", None)
        if session_engine is not None:
            session_engine.stop_at_roll_pause = True

    def _set_roll_pause(self, held: bool) -> None:
        self.engine.stop_at_roll_pause = held
        session_engine = getattr(self.session, "engine", None)
        if session_engine is not None:
            session_engine.stop_at_roll_pause = held

    def _park_live_roll(self, result: dict) -> bool:
        if not isinstance(result, dict) or result.get("status") != "waiting_roll":
            return False
        self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
        return True

    def _may_continue(self, pending: dict, *, player_only: bool = False) -> bool:
        """The acting seat continues its own roll. A host with no seat, who may
        direct any party member, may also continue the roll that move asked for."""
        if pending.get("actor") == self._actor():
            return True
        return (not player_only and not getattr(_request_ctx, "seat", None)
                and pending.get("actor") in {member.id for member in self._party_pcs()})

    def _continue_parked_roll(self, *, player_only: bool = False) -> tuple[bool, str | None, dict]:
        pending = ((self.engine.campaign.procedure_state or {}).get("pending")
                   if isinstance(self.engine.campaign.procedure_state, dict) else None)
        if not isinstance(pending, dict) or pending.get("kind") != "waiting_roll":
            return False, "No roll is waiting", self.state_payload()
        if not self._may_continue(pending, player_only=player_only):
            return False, "Waiting for the acting player", self.state_payload()
        saved = pending.get("spec")
        if not isinstance(saved, dict) or not saved.get("type"):
            return False, "The waiting roll has no command", self.state_payload()
        held = self.engine.stop_at_roll_pause
        self._set_roll_pause(False)
        try:
            if self.last_held_turn:
                return self._resume_held_turn(dict(saved))
            return self._finish_saved_live_command(dict(saved))
        finally:
            self._set_roll_pause(held)

    def _finish_saved_live_command(self, saved: dict) -> tuple[bool, str | None, dict]:
        try:
            result = execute_action(saved, self.engine)
            result = self._enrich(result)
        except EngineError as exc:
            self.transcript.append({
                "role": "system", "text": player_rejection(exc),
                "meta": {"kind": "rejection", "reason": str(exc)},
            })
            return False, str(exc), self.state_payload()
        if result.get("status") == "waiting_roll":
            self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
            return True, None, self.state_payload()
        self._present_finished_command(saved, result)
        return True, None, self.state_payload()

    def _resume_held_turn(self, saved: dict) -> tuple[bool, str | None, dict]:
        held = self.last_held_turn or {}
        parked = held.get("tr")
        text = str(held.get("text") or "")
        try:
            finished = execute_action(saved, self.engine)
            finished = self._enrich(finished)
        except EngineError as exc:
            self.transcript.append({
                "role": "system", "text": player_rejection(exc),
                "meta": {"kind": "rejection", "reason": str(exc)},
            })
            return False, str(exc), self.state_payload()
        if finished.get("status") == "waiting_roll":
            self.transcript.append({"role": "system", "text": describe_result(finished), "meta": finished})
            return True, None, self.state_payload()
        tr = self.session.continue_parked_turn(parked, finished)
        if tr.parked or any(
            isinstance(row, dict) and row.get("status") == "waiting_roll" for row in tr.results
        ):
            self.last_held_turn = {"text": text, "tr": tr}
            self.transcript.append({
                "role": "system", "text": "Waiting for the roll",
                "meta": {"kind": "waiting_roll", "status": "waiting_roll"},
            })
            return True, None, self.state_payload()
        self.last_held_turn = None
        return True, None, self._present_turn(text, tr, player_already=True)

    def _present_finished_command(self, spec: dict, result: dict) -> None:
        kind = str(spec.get("type") or result.get("kind") or "")
        if kind == "roll_round":
            prior = self.last_roll_prior_token
            if prior is None:
                prior = max(0, int(self._pc().data.get("round_token") or 0) - 1)
            self._present_roll_round(result, prior)
            self.last_roll_prior_token = None
            return
        if kind == "use_ability":
            self._remember_theater(result)
            self._remember_incoming(None)
            self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
            self._speak_clock_beat(result)
            self._append_omens()
            return
        if kind == "strike":
            self._remember_theater(result)
            self._remember_incoming(None)
            self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
            self._speak_clock_beat(result)
            self._append_omens()
            return
        if kind == "improvise":
            world = self.engine._world_item(str(spec.get("item") or ""))
            if world is not None:
                result["item_name"] = world.name
            self._remember_theater(result)
            self._remember_incoming(None)
            self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
            return
        if kind == "look":
            self._remember_gate(result)
            self.last_callout = None
            self._speak_theater([result], "I look harder into the fog.")
            self._notice([result])
            self._append_omens()
            return
        if kind == "study":
            self._remember_gate(result)
            self.last_callout = None
            self._speak_theater([result], "I examine the mark.")
            self._notice([result])
            self._append_omens()
            return
        if kind == "examine":
            self._remember_gate(result)
            self.last_callout = None
            label = str(result.get("name") or spec.get("feature") or "it").strip()
            self._speak_theater([result], f"I examine {label}.")
            self._notice([result])
            self._append_omens()
            return
        if kind == "talk":
            self._remember_gate(result)
            gate = result.get("gate") if isinstance(result.get("gate"), dict) else None
            action = str((gate or {}).get("action") or "").strip()
            if action:
                pc = self._pc()
                self.transcript.append({
                    "role": "player", "text": action, "who": pc.name, "seat": pc.id,
                })
            if result.get("granted"):
                self.last_callout = {"kind": "received", "item": result.get("item") or result["granted"],
                                     "by": result.get("who")}
            else:
                self.last_callout = None
            self._record_speech(result)
            self._notice([result])
            return
        if kind == "react":
            counter = result.get("counter") if isinstance(result, dict) else None
            if isinstance(counter, dict):
                self._remember_theater({
                    "kind": "react",
                    "reaction": result.get("reaction"),
                    "counter": counter,
                })
            self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
            resolution = result.get("resolution") if isinstance(result, dict) else None
            if isinstance(resolution, dict):
                self.last_attack = resolution
                nxt = resolution.get("next_pending")
                if not isinstance(nxt, dict):
                    nxt = self._pc().data.get("pending_attack")
                self._remember_incoming(nxt if isinstance(nxt, dict) else None)
                self.transcript.append({
                    "role": "system", "text": describe_result(resolution), "meta": resolution})
                self._append_omens()
            return
        if kind == "resolve":
            self.last_attack = result
            nxt = result.get("next_pending") if isinstance(result, dict) else None
            if not isinstance(nxt, dict):
                nxt = self._pc().data.get("pending_attack")
            self._remember_incoming(nxt if isinstance(nxt, dict) else None)
            self._remember_theater(result)
            self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
            self._append_omens()
            return
        if kind == "kernel_action":
            public = {key: value for key, value in result.items() if key not in kernels.STATE_FIELDS}
            self.transcript.append({"role": "system", "text": describe_result(public), "meta": public})
            return
        self._remember_theater(result)
        if result.get("kind") == "check" and result.get("result"):
            self.last_check = result["result"]
        if result.get("kind") == "attack" and result.get("result"):
            self.last_attack = result["result"]
        self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
        self._append_omens()
        self._notice([result])

    def roll_round(self) -> dict:
        # First pool roll of the session parks until the player continues.
        # Do not wait on (or call) the LLM — clock/omen prose stays the authored engine line.
        prior_token = int(self._pc().data.get("round_token") or 0)
        r = execute_action({"type": "roll_round", "actor": self._actor()}, self.engine)
        if r.get("status") == "waiting_roll":
            self.last_roll_prior_token = prior_token
            self.last_shown = None
            self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
            return self.state_payload()
        self._present_roll_round(r, prior_token)
        return self.state_payload()

    def _present_roll_round(self, r: dict, prior_token: int) -> None:
        self.last_shown = r.get("shown") or []
        self.last_gate = None
        self.last_theater = None
        self.last_callout = None
        # Dicebound (D-015): enemies may open on this new player round.
        pending = r.get("pending_attack") or self._pc().data.get("pending_attack")
        self._remember_incoming(pending if isinstance(pending, dict) else None)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        first_pool = prior_token == 0
        if first_pool:
            clock = str(r.get("clock") or "").strip()
            if clock:
                beat = {"kind": "clock", "line": clock, "note": clock, "name": "the place"}
                self.transcript.append({"role": "system", "text": clock, "meta": beat})
            self._append_omens(narrate=False)
        else:
            self._speak_clock_beat(r)
            self._append_omens()

    def _remember_omen(self, result: dict) -> None:
        """Surface the Red Die roll for the phone theater, distinct from action d20s."""
        if result.get("kind") != "omen":
            return
        self.last_omen = {
            "kind": "omen",
            "die": result.get("die") or "red",
            "die_label": result.get("die_label") or "Red Die",
            "d20": result.get("d20"),
            "dice": list(result.get("dice") or ([result["d20"]] if result.get("d20") is not None else [])),
            "name": result.get("name") or "",
            "table": result.get("table") or "",
            "line": result.get("line") or result.get("effect") or "",
            "tier": result.get("tier") or "",
            "does": result.get("does") or "",
        }

    def _append_omens(self, *, narrate: bool = True) -> None:
        """A loss of hit points or Sanity may have rolled a table the action did not return.

        ``narrate=False`` keeps the Red Die chrome and an authored system line without
        calling the LLM (used for the first pool roll so dice are not held up).
        """
        for result in self.engine._results:
            kind = result.get("kind")
            if kind not in ("omen", "death", "victory", "rout", "objective",
                            "objective_update") or result.get("_shown"):
                continue
            result["_shown"] = True
            if kind == "omen":
                self._remember_omen(result)
                if narrate:
                    self._speak_theater([result], "Something takes hold.")
                else:
                    line = describe_result(result) or str(result.get("line") or "").strip()
                    if line:
                        self.transcript.append({"role": "system", "text": line, "meta": result})
                continue
            self.transcript.append({
                "role": "system", "text": describe_result(result), "meta": result,
            })

    def use_ability(self, item: str, ability: str, target: str | None,
                    spend: dict | None = None) -> tuple[bool, str | None]:
        try:
            spec = {"type": "use_ability", "actor": self._actor(), "item": item,
                    "ability": ability, "target": target or None}
            if spend:
                spec["spend"] = spend
            r = execute_action(spec, self.engine)
            r = self._enrich(r)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        self._remember_theater(r)
        # Dicebound enemies open on roll_round, not on a connecting blow (D-015).
        self._remember_incoming(None)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        self._speak_clock_beat(r)
        self._append_omens()
        return True, None

    def equip(self, item: str, replace: str | None = None) -> tuple[bool, str | None]:
        """Ready an item into a hand (D-019). It is active next round."""
        try:
            r = execute_action({"type": "equip", "actor": self._actor(), "item": item,
                                "replace": replace}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def unequip(self, item: str) -> tuple[bool, str | None]:
        """Stow a hand item back into the pack."""
        try:
            r = execute_action({"type": "unequip", "actor": self._actor(), "item": item},
                               self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def strike(self, target: str, attribute: str | None = None) -> tuple[bool, str | None]:
        """A bare-fisted attack — the fallback when no weapon is in hand."""
        try:
            r = execute_action({"type": "strike", "actor": self._actor(), "target": target,
                                "attribute": attribute or None}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        self._remember_theater(r)
        # Round-start opens the enemy blow; a fist hit only wakes the threat.
        self._remember_incoming(None)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        self._speak_clock_beat(r)
        self._append_omens()
        return True, None

    def improvise(self, item: str, ability: str | None = None,
                  target: str | None = None) -> tuple[bool, str | None]:
        """Grab a room object and use it in the same round (D-019)."""
        try:
            r = execute_action({"type": "improvise", "actor": self._actor(), "item": item,
                                "ability": ability or None, "target": target or None},
                               self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        world = self.engine._world_item(item)
        if world is not None:
            r["item_name"] = world.name
        self._remember_theater(r)
        self._remember_incoming(None)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def take(self, item: str) -> tuple[bool, str | None]:
        try:
            r = execute_action({"type": "take", "actor": self._actor(), "item": item}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        self.last_callout = self._callout_from_results([r]) or self.last_callout
        self._notice([r])
        return True, None

    def study(self, feature: str = "barrel") -> tuple[bool, str | None]:
        """Spend Vision to read a mark the glance does not show."""
        try:
            r = execute_action(
                {"type": "study", "actor": self._actor(), "feature": feature}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        self._remember_gate(r)
        self.last_callout = None
        self._speak_theater([r], "I examine the mark.")
        self._notice([r])
        self._append_omens()
        return True, None

    def recall(self, feature: str = "barrel") -> tuple[bool, str | None]:
        """Spend Insight, once the mark is seen, and write the journal clue."""
        try:
            r = execute_action(
                {"type": "recall", "actor": self._actor(), "feature": feature}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.last_callout = None
        self._speak_theater([r], "I remember where I have seen that mark.")
        self._notice([r])
        return True, None

    def look(self) -> tuple[bool, str | None]:
        try:
            r = execute_action({"type": "look", "actor": self._actor()}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        self._remember_gate(r)
        self.last_callout = None
        self._speak_theater([r], "I look harder into the fog.")
        self._notice([r])
        self._append_omens()
        return True, None

    def glance(self) -> tuple[bool, str | None]:
        """Look around. No roll: open objects become something the player can take."""
        try:
            r = execute_action({"type": "glance", "actor": self._actor()}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.last_callout = None
        self._speak_theater([r], "I look around.")
        self._notice([r])
        return True, None

    def examine(self, feature: str) -> tuple[bool, str | None]:
        try:
            r = execute_action(
                {"type": "examine", "actor": self._actor(), "feature": feature}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        self._remember_gate(r)
        self.last_callout = None
        label = str(r.get("name") or feature or "it").strip()
        self._speak_theater([r], f"I examine {label}.")
        self._notice([r])
        self._append_omens()
        return True, None

    def review_journal(self, entry_id: str) -> tuple[bool, str | None]:
        """Mark a Journal codex row as reviewed (clears new/updated)."""
        try:
            self.engine.review_journal_entry(self._actor(), entry_id)
        except EngineError as e:
            return False, str(e)
        return True, None

    def read(self, item: str) -> tuple[bool, str | None]:
        """Re-read a document or clue in the pack / hand / on the ground."""
        try:
            r = execute_action(
                {"type": "read", "actor": self._actor(), "item": item}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if r.get("gate"):
            self._remember_gate(r)
        self.last_callout = None
        self._speak_theater(
            [r], f"I read {r.get('name') or item}.", meta=r)
        self._notice([r])
        self._append_omens()
        return True, None

    def move(self, location: str) -> tuple[bool, str | None]:
        try:
            r = execute_action(
                {"type": "move", "actor": self._actor(), "location": location}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.last_callout = None
        if not r.get("stayed"):
            name = str(r.get("name") or location).strip()
            self._speak_theater([r], f"I go to {name}.")
        self._append_omens()
        return True, None

    def force_exit(self, location: str, spend: dict | None = None) -> tuple[bool, str | None]:
        """Shoulder a locked door: spend pool, roll the authored check, maybe bleed."""
        try:
            r = execute_action(
                {"type": "force_exit", "actor": self._actor(), "location": location,
                 "spend": spend},
                self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if r.get("gate"):
            self._remember_gate(r)
        self.last_callout = None
        line = describe_result(r) or (r.get("note") or "You force the door.")
        self.transcript.append({"role": "system", "text": line, "meta": r})
        self._notice([r])
        self._append_omens()
        return True, None

    def depart(self) -> tuple[bool, str | None]:
        """Cast off — with the skiffman, or alone on the abandoned skiff."""
        try:
            r = execute_action({"type": "depart", "actor": self._actor()}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.last_callout = None
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        self._notice([r])
        return True, None

    def talk(self, topic: str, ability: str | None = None) -> tuple[bool, str | None]:
        try:
            spec = {"type": "talk", "actor": self._actor(), "topic": topic}
            if ability:
                spec["ability"] = ability
            r = execute_action(spec, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        self._remember_gate(r)
        gate = r.get("gate") if isinstance(r.get("gate"), dict) else None
        action = str((gate or {}).get("action") or "").strip()
        if action:
            pc = self._pc()
            self.transcript.append({
                "role": "player",
                "text": action,
                "who": pc.name,
                "seat": pc.id,
            })
        if r.get("granted"):
            self.last_callout = {"kind": "received", "item": r.get("item") or r["granted"],
                                 "by": r.get("who")}
        else:
            self.last_callout = None
        self._record_speech(r)
        self._notice([r])
        return True, None

    def _creation_error(self, hp, sanity, dice=None) -> str | None:
        """Validate the whole creation choice before any part of it is written."""
        if hp is not None or sanity is not None:
            if hp is None or sanity is None:
                return "HP and Sanity are both required"
            pc = self._pc()
            level = int(pc.data.get("level", 1) or 1)
            tuned = profile_for(self.engine.campaign.ruleset).get("rules") or {}
            issues = validate_vitals(
                level, hp, sanity,
                starting=tuned.get("starting_vitals"),
                per_level=tuned.get("vitals_per_level"),
                min_hp=int(tuned.get("min_hp", 1)),
                min_sanity=int(tuned.get("min_sanity", 1)),
            )
            if issues:
                return "; ".join(issues)
        if dice is not None:
            tuned = profile_for(self.engine.campaign.ruleset).get("rules") or {}
            issues = validate_character_dice(dice, tuned)
            if issues:
                return "; ".join(issues)
        return None

    def _set_vitals(self, hp, sanity) -> tuple[bool, str | None]:
        if hp is None or sanity is None:
            return True, None
        try:
            execute_action({"type": "set_vitals", "actor": self._actor(), "hp": hp,
                            "sanity": sanity}, self.engine)
        except EngineError as e:
            return False, str(e)
        return True, None

    def forge_dice(self, dice: list, hp=None,
                   sanity=None) -> tuple[bool, str | None]:
        err = self._creation_error(hp, sanity, dice)
        if err:
            return False, err
        ok, err = self._set_vitals(hp, sanity)
        if not ok:
            return False, err
        try:
            r = execute_action({"type": "set_dice", "actor": self._actor(), "dice": dice}, self.engine)
        except EngineError as e:
            return False, str(e)
        self.transcript.append({
            "role": "system",
            "text": "Dice forged. The faces are the stats.",
            "meta": r,
        })
        return True, None

    def _character_options(self) -> tuple[dict, list[dict]]:
        """The builder sheet and premade cast for this table's ruleset."""
        ruleset = self.engine.campaign.ruleset
        profile = profile_for(ruleset)
        key = (ruleset, json.dumps(profile, sort_keys=True, default=str))
        cache = self.__dict__.setdefault("_character_cache", {})
        if key not in cache:
            cache.clear()
            cache[key] = (creation.schema(ruleset, profile), [
                {k: row[k] for k in ("id", "name", "concept", "draft", "sheet")}
                for row in creation.premades(ruleset, profile) if not row["issues"]
            ])
        return cache[key]

    def _character_choice(self, pc) -> dict | None:
        """While a new run's character is open: what the player can pick from."""
        if pc.data.get("sheet_chosen", True):
            return None
        shape, cast = self._character_options()
        profile = profile_for(self.engine.campaign.ruleset)
        return {
            "ruleset": self.engine.campaign.ruleset,
            "ruleset_name": str(profile.get("name") or self.engine.campaign.ruleset),
            "template": shape.get("template"),
            "schema": shape,
            "premades": cast,
            "written": {
                "name": pc.name,
                # A short tag for the cast card — never the full background essay.
                # Party load may copy background into occupation when occupation is
                # blank; that dump must not become the chargen "concept".
                "concept": _written_concept(pc.data),
            },
            "draft": deepcopy(self.__dict__.get("_character_drafts", {}).get(pc.id)),
        }

    def check_character(self, sheet: dict, roll: str | None = None, rev: int = 0) -> dict:
        """Run the ruleset's creation rules over the builder's draft (nothing is
        written to the campaign). A roll keeps only what the dice changed."""
        pc = self._pc()
        draft, result = creation.check_draft(self.engine.campaign.ruleset, sheet, roll=roll)
        drafts = self.__dict__.setdefault("_character_drafts", {})
        drafts[pc.id] = {"rev": int(rev or 0), "rolled": bool(roll), "sheet": draft,
                         "result": result}
        return self.state_payload()

    def choose_character(self, mode: str, premade: str = "",
                         sheet: dict | None = None) -> tuple[bool, str | None]:
        try:
            r = execute_action({"type": "choose_character", "actor": self._actor(),
                                "mode": mode, "premade": premade, "sheet": sheet}, self.engine)
        except EngineError as e:
            return False, str(e)
        self.__dict__.get("_character_drafts", {}).pop(r.get("actor"), None)
        text = {
            "written": f"You play {r.get('name')} as the scenario wrote them.",
            "forge": "Forge your dice.",
            "built": f"{r.get('name')} is built and ready.",
        }.get(r.get("source"), f"You take up {r.get('name')}.")
        self.transcript.append({"role": "system", "text": text, "meta": r})
        return True, None

    def keep_dice(self, hp=None, sanity=None) -> tuple[bool, str | None]:
        err = self._creation_error(hp, sanity)
        if err:
            return False, err
        ok, err = self._set_vitals(hp, sanity)
        if not ok:
            return False, err
        try:
            r = execute_action({"type": "accept_dice", "actor": self._actor()}, self.engine)
        except EngineError as e:
            return False, str(e)
        self.transcript.append({
            "role": "system",
            "text": "Kept the example dice.",
            "meta": r,
        })
        return True, None

    def react(self, reaction_id: str) -> tuple[bool, str | None]:
        """Spend a defence reaction's dice against the pending enemy attack."""
        try:
            r = execute_action({"type": "react", "actor": self._actor(), "reaction": reaction_id},
                               self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        # The enemy d20 stays where it was staged. The counter is a player die,
        # not a second tumble of the same strike.
        counter = r.get("counter") if isinstance(r, dict) else None
        if isinstance(counter, dict):
            self._remember_theater({
                "kind": "react",
                "reaction": r.get("reaction"),
                "counter": counter,
            })
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        resolution = r.get("resolution") if isinstance(r, dict) else None
        if isinstance(resolution, dict):
            # D-038: the failed counter has already landed its blow. The counter's own
            # die stays the theater; the blow's damage is last_attack and the next line.
            self.last_attack = resolution
            nxt = resolution.get("next_pending")
            if not isinstance(nxt, dict):
                nxt = self._pc().data.get("pending_attack")
            self._remember_incoming(nxt if isinstance(nxt, dict) else None)
            self.transcript.append({
                "role": "system", "text": describe_result(resolution), "meta": resolution})
            self._append_omens()
        return True, None

    def resolve_attack(self) -> tuple[bool, str | None]:
        """Commit the pending enemy attack: hit/miss, then the damage die."""
        try:
            r = execute_action({"type": "resolve", "actor": self._actor()}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": player_rejection(e),
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if self._park_live_roll(r):
            return True, None
        self.last_attack = r
        # Multi-foe wave may promote the next pending blow (D-015).
        nxt = r.get("next_pending") if isinstance(r, dict) else None
        if not isinstance(nxt, dict):
            nxt = self._pc().data.get("pending_attack")
        self._remember_incoming(nxt if isinstance(nxt, dict) else None)
        self._remember_theater(r)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        self._append_omens()
        return True, None

    def _remember_utterance(self, entry: dict) -> None:
        """Project speech into campaign + Mnestic memory (graph spine P0)."""
        from .graph import ground_utterance, sync_quorum
        from .state import new_id, now
        text = str((entry or {}).get("text") or "").strip()
        if not text:
            return
        # Reachability ceiling before speech lands in shared memory (P2).
        text = ground_utterance(self.engine.campaign, text)
        if not text:
            return
        row = {
            "id": new_id("utt"),
            "role": str(entry.get("role") or ""),
            "who": str(entry.get("who") or entry.get("seat") or ""),
            "text": text[:2000],
            "ts": now(),
        }
        utts = getattr(self.engine.campaign, "utterances", None)
        if utts is None:
            self.engine.campaign.utterances = []
            utts = self.engine.campaign.utterances
        utts.append(row)
        if len(utts) > 400:
            del utts[:-400]
        # Keep said / utterance projection current even before the next engine save.
        try:
            sync_quorum(self.engine.campaign)
        except Exception:
            pass
        mirror = getattr(getattr(self.engine, "store", None), "mirror", None)
        if mirror is not None and getattr(mirror, "ok", False):
            try:
                mirror.record_utterance(self.engine.campaign.id, row)
            except Exception:
                pass

    def commit_action(self, action, *args, **kwargs):
        """Under the table lock, publish gameplay only after SQLite commits it.

        A connection with no session is refused by the Rust gate first. That
        refusal does not write the campaign. An attached procedure command is
        applied by the native host, then this method stores the new save.
        """
        refusal = self._refusal_for_command()
        if refusal is not None:
            raise NoSession(refusal)
        held_presence = json.loads(json.dumps(self.presence.state))
        view = copy(self)
        view.lock = threading.RLock()
        view._write_enabled = False
        view.engine = copy(self.engine)
        view.engine.campaign = deepcopy(self.engine.campaign)
        view.engine.persist = False
        view.engine.store = None
        view.seats = deepcopy(self.seats)
        view.seats.path = None
        draft = copy(self)
        draft._write_enabled = False
        draft.engine = copy(self.engine)
        draft.engine.campaign = deepcopy(self.engine.campaign)
        draft.engine.roller = deepcopy(self.engine.roller)
        draft.engine._results = deepcopy(self.engine._results)
        draft.engine.store = None
        draft.session = copy(self.session)
        draft.session.engine = draft.engine
        draft.session.turns = list(self.session.turns)
        self._bind_request_session(draft.engine)
        draft.session.engine = draft.engine
        if self.session.gm is not None:
            draft.session.gm = copy(self.session.gm)
            draft.session.gm.engine = draft.engine
            draft.session.gm.history = list(self.session.gm.history)
        fields = ("transcript", *(key for key in vars(self) if key.startswith("last_")))
        for field in fields:
            setattr(draft, field, deepcopy(getattr(self, field)))
            setattr(view, field, deepcopy(getattr(self, field)))
        self.turn_view = view
        self.turn_pending.set()
        try:
            result = action(draft, *args, **kwargs)
            contents = draft._dump_transcript()
            # A refusal that leaves play, the roller, and the transcript as they
            # were must not stamp a new updated_at. create_campaign always does.
            unchanged = (
                draft.engine.campaign.state_signature() == self.engine.campaign.state_signature()
                and contents == self._dump_transcript()
                and draft.engine.campaign.roller_state == self.engine.campaign.roller_state
            )
            if unchanged:
                self.presence.state = held_presence
                self.presence.persist()
                return result
            self.store.create_campaign(draft.engine.campaign, transcript=contents)
            draft.engine.store = self.store
            self.engine = draft.engine
            self.session = draft.session
            bind_engine_session(
                self.engine, self.presence, TABLE_CONNECTION, role="gm",
            )
            bind_engine_session(
                self.session.engine, self.presence, TABLE_CONNECTION, role="gm",
            )
            for field in fields:
                setattr(self, field, getattr(draft, field))
            self._transcript_written = (draft.engine.campaign.id, contents)
            self.bump_state_revision()
            self._publish_campaign()
            return result
        except Exception:
            self.presence.state = held_presence
            self.presence.persist()
            raise
        finally:
            self.turn_pending.clear()
            self.turn_view = None

    def _logged_engine_result(self, action, *args) -> dict:
        result = action(self.engine, self._actor(), *args)
        self.transcript.append({"role": "system", "text": describe_result(result), "meta": result})
        return self.state_payload()

    def player_message(self, text: str) -> dict:
        pc = self._pc()
        entry = {"role": "player", "text": text, "who": pc.name, "seat": pc.id}
        self.transcript.append(entry)
        self.transcript = self.transcript[-200:]
        self._remember_utterance(entry)
        return self.state_payload()

    def _logs_player_line(self) -> bool:
        """A human GM's own narration is not a player's line."""
        return not (self.session.manual and getattr(_request_ctx, "gm", False))

    def _may_command(self) -> bool:
        """``@`` lines are the human GM's. A player's request never carries that."""
        return getattr(_request_ctx, "gm", None) is not False

    def turn(self, text: str) -> dict:
        start = time.perf_counter()
        pc = self._pc()
        spoken = {} if self._may_command() else {"commands": False}
        tr = self.session.turn(text, actor=pc.id, **spoken)
        self.last_turn_ms = int((time.perf_counter() - start) * 1000)
        if tr.parked or any(
            isinstance(row, dict) and row.get("status") == "waiting_roll" for row in tr.results
        ):
            if self._logs_player_line():
                player_entry = {
                    "role": "player", "text": text,
                    "who": pc.name, "seat": pc.id,
                }
                self.transcript.append(player_entry)
                self._remember_utterance(player_entry)
            self.last_held_turn = {"text": text, "tr": tr}
            self.transcript.append({
                "role": "system", "text": "Waiting for the roll",
                "meta": {"kind": "waiting_roll", "status": "waiting_roll"},
            })
            return self.state_payload()
        return self._present_turn(text, tr)

    def _present_turn(self, text: str, tr, *, player_already: bool = False) -> dict:
        pc = self._pc()
        if tr.narration:
            self.engine.learn_places_mentioned(pc.id, tr.narration)
        player_entry = {
            "role": "player", "text": text,
            "who": pc.name, "seat": pc.id,
        }
        if self._logs_player_line() and not player_already:
            self.transcript.append(player_entry)
            self._remember_utterance(player_entry)
        spoken = tr.narration if self.session.manual else self._address_by_name(tr.narration)
        # A refused step does not happen. The model's arrival prose would
        # otherwise tell the player they left while the engine kept them here.
        move_rejected = any(
            (rej.get("action") or {}).get("type") == "move" for rej in tr.rejections)
        move_ok = any(r.get("kind") == "move" for r in tr.results)
        if move_rejected and not move_ok:
            spoken = ""
        if spoken:
            # Only letter / place-clock ink skips bubbles. A move or look that
            # carries Skiffman speech must still lift into dialogue cards —
            # treating those as page-ink was folding talk into the narrative.
            ink_kinds = {"read", "clock"}
            kinds = {str(r.get("kind") or "") for r in tr.results}
            if self.session.manual:
                entry = {"role": "gm", "text": spoken}
                self.transcript.append(entry)
                self._remember_utterance(entry)
            elif kinds and kinds <= ink_kinds:
                spoken = self._strip_invented_speech(spoken)
                meta = tr.results[0] if len(tr.results) == 1 else {"kind": next(iter(kinds))}
                entry = {"role": "gm", "text": spoken, "meta": meta}
                entry = self._with_page(entry, tr.results)
                self.transcript.append(entry)
                self._remember_utterance(entry)
            else:
                # Split NPC speech out of the narration into its own bubble(s), so an NPC
                # line shows with a name + avatar instead of being folded into the scene.
                prose, bubbles = self._split_dialogue(spoken, player_text=text)
                entry = {"role": "gm", "text": prose, "bubbles": bubbles}
                entry = self._with_page(entry, tr.results)
                self.transcript.append(entry)
                self._remember_utterance(entry)
        elif not tr.results and not tr.rejections and not self.session.manual:
            self.transcript.append({
                "role": "system",
                "text": "The GM did not answer. Is Ollama still running on the PC?",
            })
        for r in tr.results:
            if r.get("kind") == "kernel_action":
                r = {key: value for key, value in r.items() if key not in kernels.STATE_FIELDS}
            r = self._enrich(r)
            self._remember_gate(r)
            if r.get("kind") == "check" and r.get("result"):
                self.last_check = r["result"]
            if r.get("kind") == "roll_round":
                self.last_shown = r.get("shown")
            if r.get("kind") == "talk":
                self._record_speech(r, player_text=text)
                continue
            if r.get("kind") in ("read", "move", "examine", "glance", "look", "omen", "clock"):
                if r.get("kind") == "omen":
                    r["_shown"] = True
                    self._remember_omen(r)
                facts = self._result_facts(r)
                # Look/glance keep the session's colour; the engine note is a
                # feature dump for the scene, not a second speech bubble that
                # would shadow "step to the edge" / "fog stays shut".
                keep_spoken = bool(spoken) and (
                    self._narration_touches_page(spoken, facts)
                    or r.get("kind") in ("look", "glance"))
                if keep_spoken:
                    for e in reversed(self.transcript):
                        if e.get("role") == "gm" and "meta" not in e:
                            e["meta"] = r
                            self._with_page(e, [r])
                            break
                    # Read already spoken: ensure the page block is attached somewhere.
                    if r.get("kind") == "read" and not any(
                            e.get("page") for e in self.transcript
                            if (e.get("meta") or {}).get("kind") == "read"):
                        for e in reversed(self.transcript):
                            if e.get("role") == "gm":
                                e["meta"] = e.get("meta") or r
                                self._with_page(e, [r])
                                break
                    continue
                # Session narration missed this beat — last resort is the engine line.
                line = describe_result(r)
                if line or r.get("kind") == "read":
                    entry = {"role": "gm", "text": line or "", "meta": r}
                    self.transcript.append(self._with_page(entry, [r]))
                continue
            line = describe_result(r)
            if line:
                self.transcript.append({"role": "system", "text": line, "meta": r})
            self._speak_clock_beat(r, spoken=spoken)
        for rej in tr.rejections:
            reason = str(rej.get("reason") or "")
            # Model noise (invented verbs / prompt placeholders) stays out of theater.
            if reason.startswith("Unknown action type:"):
                continue
            if "<" in reason and ">" in reason:
                continue
            if "id from Ways out" in reason or "Ways out" in reason:
                continue
            self.transcript.append({
                "role": "system", "text": rej.get("player") or player_rejection(reason),
                "meta": {"kind": "rejection", "reason": reason},
            })
        # Keep memory bounded; the engine's logs remain the durable record.
        if len(self.transcript) > 200:
            self.transcript = self.transcript[-200:]
        # Surface the most recent item gained or lost this turn as a short toast.
        # Cleared on the next turn with no item change (phone also auto-dismisses).
        self.last_callout = self._callout_from_results(tr.results)
        self._notice(tr.results, spoken if tr.narration else "")
        return self.state_payload()

    def reset(self) -> dict:
        """Wipe the live table to a fresh campaign of the scenario on disk.

        The previous campaign row stays in the store ("this one stays saved").
        The phone must re-forge dicebound vitals/dice before play continues.
        Reloads the YAML so New game picks up authored party dice / places
        edited while the table was running.
        """
        path = str(getattr(self, "scenario_path", "") or "").strip()
        if path:
            try:
                self.scenario = load_scenario(path)
                self.scenario_revision = document_revision(path, self.scenario.raw)
            except (OSError, ValueError):
                # Keep the in-memory book if the file is briefly unreadable.
                pass
        cid = f"{self.base_campaign}-{time.strftime('%Y%m%d-%H%M%S')}-{secrets.token_hex(2)}"
        seed = self.seed
        if self.deterministic and seed is None:
            seed = secrets.randbelow(2**31 - 1) + 1
            self.seed = seed
        campaign = self.scenario.build_campaign(cid, seed=seed if self.deterministic else None)
        _stamp_campaign_provenance(
            campaign, self.store, self.scenario, seed=seed,
            play_source=getattr(self, "play_source", "human"),
            deterministic=getattr(self, "deterministic", True),
            scenario_path=getattr(self, "scenario_path", None),
        )
        self.store.create_campaign(campaign, head_slot=self.base_campaign)
        self.engine = Engine(
            campaign, store=self.store,
            roller=Roller(seed=seed) if self.deterministic else Roller(),
        )
        self.session = Session(self.scenario, self.engine, provider=self.provider, manual=self.session.manual)
        self._hold_live_rolls()
        self.transcript = [{
            "role": "system",
            "text": f"A new game begins at {self._location_name()}.",
        }]
        self.last_gate = None
        self.last_theater = None
        self.last_incoming = None
        self.last_omen = None
        self.last_shown = None
        self.last_check = None
        self.last_attack = None
        self.last_turn_ms = None
        self.last_callout = None
        self.last_held_turn = None
        self.last_roll_prior_token = None
        self.seats = SeatRegistry.for_store(self.store.path, cid)
        self._persist_transcript()
        self._publish_campaign()
        self.bump_state_revision()
        return self.state_payload()

    def library_payload(self, host: str) -> dict:
        """Scenarios on disk, which one is on the table, and how a phone joins."""
        running = Path(getattr(self, "scenario_path", "") or "")
        running = running.resolve() if str(running) else None
        root = _scenarios_dir()
        files = sorted(root.glob("*.yaml")) if root.is_dir() else []
        known = {path.resolve() for path in files}
        if running and running.is_file() and running not in known:
            files = [*files, running]
        scenarios = []
        for path in files:
            entry = {
                "file": path.name,
                "running": bool(running and path.resolve() == running),
            }
            try:
                scenario = load_scenario(str(path))
            except (OSError, ValueError) as exc:
                entry["error"] = str(exc)
                entry["title"] = path.stem
                scenarios.append(entry)
                continue
            # Journal sidecars and incomplete YAML parse as empty scenarios —
            # keep them out of the launch shelf.
            hard = [
                issue for issue in scenario.validate()
                if not str(issue).startswith("warning:")
            ]
            if hard or not scenario.locations or not scenario.starting_location:
                continue
            place = scenario.location(scenario.starting_location)
            entry.update({
                "id": scenario.id,
                "title": scenario.title,
                "ruleset": scenario.ruleset,
                "description": scenario.description or "",
                "setup": scenario.setup or "",
                "start": place.name if place is not None else scenario.starting_location,
            })
            scenarios.append(entry)
        return {
            "ok": True,
            "running_file": running.name if running else "",
            "running_title": self.scenario.title,
            "provider": getattr(self.provider, "name", ""),
            "token": self.token,
            "bases": _join_bases(host, getattr(self, "listen_port", 0)),
            "join_url": self.join_url(host),
            "public_url": self.public_url,
            "scenarios": scenarios,
        }

    def launch(self, filename: str, *, fresh: bool = True) -> tuple[bool, str | None]:
        """Switch the table to a campaign for ``filename``.

        The file must be a basename inside the scenarios directory. The previous
        campaign stays in the database; the phone and the GM now read the new one.
        """
        raw = str(filename or "").strip()
        name = Path(raw).name
        if not raw or name != raw or not name.endswith((".yaml", ".yml")):
            return False, "pick a scenario from the library"
        root = _scenarios_dir()
        path = (root / name).resolve()
        if path.parent != root or not path.is_file():
            return False, "that scenario is not in the library"
        try:
            scenario = load_scenario(str(path))
        except (OSError, ValueError) as exc:
            return False, str(exc)
        head = None if fresh else self.store.campaign_head(self.base_campaign, scenario.id)
        campaign = self.store.load_campaign(head) if head else None
        hard = [issue for issue in scenario.validate(campaign=campaign) if not str(issue).startswith("warning:")]
        if hard:
            return False, "; ".join(hard)
        if campaign is None:
            campaign_id = (
                f"{self.base_campaign}-{time.strftime('%Y%m%d-%H%M%S')}-{secrets.token_hex(4)}"
            )
            seed = self.seed
            if getattr(self, "deterministic", True) and seed is None:
                seed = secrets.randbelow(2**31 - 1) + 1
                self.seed = seed
            campaign = scenario.build_campaign(
                campaign_id, seed=seed if getattr(self, "deterministic", True) else None,
            )
            _stamp_campaign_provenance(
                campaign, self.store, scenario, seed=seed,
                play_source=getattr(self, "play_source", "human"),
                deterministic=getattr(self, "deterministic", True),
                scenario_path=str(path),
            )
        engine = Engine(
            campaign, store=self.store,
            roller=Roller(seed=self.seed) if getattr(self, "deterministic", True) else Roller(),
        )
        session = Session(scenario, engine, provider=self.provider, manual=self.session.manual)
        seats = SeatRegistry.for_store(self.store.path, campaign.id)
        seats.prune_unknown({e.id for e in seats.party_entities(campaign)})
        self._persist_transcript()
        if head is None:
            self.store.create_campaign(campaign, head_slot=self.base_campaign)
        self.scenario = scenario
        self.scenario_path = str(path)
        self.scenario_revision = document_revision(self.scenario_path, scenario.raw)
        self.engine = engine
        self.session = session
        self._hold_live_rolls()
        self.transcript = [{
            "role": "system",
            "text": f"Launched {scenario.title}. Campaign {campaign.id}.",
        }]
        self.last_gate = None
        self.last_theater = None
        self.last_incoming = None
        self.last_omen = None
        self.last_shown = None
        self.last_check = None
        self.last_attack = None
        self.last_turn_ms = None
        self.last_callout = None
        self.last_held_turn = None
        self.last_roll_prior_token = None
        self.seats = seats
        self._transcript_written = None
        self._resume_transcript()
        self._persist_transcript()
        self._publish_campaign()
        return True, None


def _scenarios_dir() -> Path:
    return paths.scenarios_dir().resolve()


_ASSET_KINDS = ("audio", "portraits", "art", "locations", "icons", "docs")


def assets_payload() -> dict:
    """Files beside each scenario, the same shelves Studio's asset library reads."""
    root = _scenarios_dir()
    rows = []
    if root.is_dir():
        for scenario in sorted(root.glob("*.yaml")):
            for kind in _ASSET_KINDS:
                folder = root / f"{scenario.stem}.{kind}"
                if not folder.is_dir():
                    continue
                for path in sorted(folder.iterdir()):
                    if path.is_file() and not path.name.startswith("."):
                        rows.append({
                            "scenario": scenario.stem,
                            "kind": kind,
                            "name": path.name,
                        })
    return {"ok": True, "assets": rows}


def pack_request(body: dict) -> dict:
    """Scan or commit a local pack. The host machine is the one Studio would browse."""
    from . import pack_import

    action = str(body.get("action") or "").strip()
    if action == "scan":
        local = str(body.get("local_path") or "").strip()
        folder = Path(local).expanduser()
        if not local or not folder.is_dir():
            raise ValueError("Choose a folder on this computer.")
        result = pack_import.scan_pack(
            local_path=str(folder),
            ruleset=str(body.get("ruleset") or "ember-lite"),
            provider_name="scripted",
            download=False,
        )
        queue = result.get("queue") if isinstance(result.get("queue"), dict) else {}
        rows = []
        for row in queue.get("rows") or []:
            if not isinstance(row, dict):
                continue
            rows.append({
                "id": str(row.get("id") or ""),
                "label": str(row.get("label") or row.get("source") or row.get("path") or ""),
                "kind": str(row.get("kind") or ""),
                "action": str(row.get("action") or ""),
            })
        return {
            "ok": True,
            "session": result.get("session") or "",
            "title": queue.get("title") or folder.name,
            "ruleset": queue.get("ruleset") or "",
            "rows": rows[:80],
            "row_count": len(rows),
        }
    if action == "commit":
        session = str(body.get("session") or "").strip()
        if not re.fullmatch(r"[0-9a-f]{12}", session):
            raise ValueError("Scan a folder before committing it.")
        result = pack_import.commit_pack(session, scenarios_dir=_scenarios_dir())
        if not isinstance(result, dict):
            raise ValueError("Pack import did not finish.")
        return result
    raise ValueError("Pack import needs a scan or a commit.")


def _port_from_host(host_header: str) -> int:
    host = (host_header or "127.0.0.1").split(",")[0].strip()
    port = "8000"
    if host.startswith("["):
        if "]" in host and host.endswith("]") is False and ":" in host.split("]", 1)[-1]:
            port = host.rsplit(":", 1)[-1]
    elif ":" in host:
        port = host.rsplit(":", 1)[-1]
    if not port.isdigit():
        return 8000
    return int(port)


def _join_bases(host_header: str, port: int = 0) -> list[str]:
    """Origins a phone on this LAN can open. The token is added by the library page."""
    listen = int(port or 0) or _port_from_host(host_header)
    return table_host.join_bases(host_header, lan_ips(), listen)


# --------------------------------------------------------------------------- #
# HTTP
# --------------------------------------------------------------------------- #
def make_server(app: App, host: str = "127.0.0.1", port: int = 8000) -> ThreadingHTTPServer:
    @contextmanager
    def readable_state():
        while not app.lock.acquire(timeout=0.02):
            view = app.turn_view
            if view is not None:
                with view.lock:
                    yield view
                return
        try:
            yield app
        finally:
            app.lock.release()

    class Handler(BaseHTTPRequestHandler):
        server_version = "DungeonMaster/0.1"

        # -- plumbing --
        def _cookies(self) -> SimpleCookie:
            cookie = SimpleCookie()
            cookie.load(self.headers.get("Cookie", ""))
            return cookie

        def _auth_role(self, supplied: str | None = None) -> str | None:
            if supplied is None:
                morsel = self._cookies().get(COOKIE)
                supplied = str(morsel.value) if morsel else ""
            if secrets.compare_digest(supplied.encode(), app.token.encode()):
                return "host"
            if app.guest_token and secrets.compare_digest(supplied.encode(), app.guest_token.encode()):
                return "guest"
            return None

        def _token_ok(self) -> bool:
            return self._auth_role() is not None

        def _revision_headers(self, revision: int) -> dict[str, str]:
            return table_host.revision_headers(revision)[0]

        def _if_none_match(self, revision: int) -> bool:
            """True when If-None-Match matches this table revision (skip body)."""
            raw = (self.headers.get("If-None-Match") or "").strip()
            return table_host.revision_headers(revision, raw)[1]

        def _seat_claim(self, view: App = app) -> tuple[str | None, str | None]:
            jar = self._cookies()
            seat = jar.get(SEAT_COOKIE)
            claim = jar.get(CLAIM_COOKIE)
            seat_id = str(seat.value) if seat else None
            claim_id = str(claim.value) if claim else None
            if seat_id and claim_id and view.seats.verify(seat_id, claim_id):
                return seat_id, claim_id
            return None, None

        def _is_gm(self, view: App = app) -> bool:
            """True for the table host.

            Solo tables (one PC): the shared token holder is the host.
            Multi-seat: only browsers that opened /gm or /edit (dm_gm cookie).
            """
            if app.guest_token:
                return self._auth_role() == "host"
            if len(view._party_pcs()) <= 1:
                return True
            morsel = self._cookies().get(GM_COOKIE)
            return bool(morsel and secrets.compare_digest(str(morsel.value), "1"))

        def _gm_screen(self, view: App = app) -> bool:
            """True when this request asked for the GM face and may see it.

            A solo token holder is the host, and is also the player. The GM
            face is the request that sends the dm_gm cookie.
            """
            morsel = self._cookies().get(GM_COOKIE)
            asked = bool(morsel and secrets.compare_digest(str(morsel.value), "1"))
            return asked and self._is_gm(view)

        def _bind_ctx(self, *, gm: bool = False) -> None:
            seat_id, _claim = self._seat_claim()
            _request_ctx.seat = seat_id
            _request_ctx.gm = gm
            if seat_id is None and not gm and (not app.guest_token or self._auth_role() == "host"):
                solo = app.seats.auto_solo(app.engine.campaign)
                if solo is not None:
                    _request_ctx.seat = solo.seat_id

        def _player_ready(self) -> bool:
            """True when this client may call player action APIs."""
            self._bind_ctx(gm=False)
            if getattr(_request_ctx, "seat", None):
                return True
            return len(app._party_pcs()) <= 1 and (not app.guest_token or self._auth_role() == "host")

        def _send(self, status: int, body: bytes, ctype: str,
                  extra: dict | None = None) -> None:
            self.send_response(status)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            if "Cache-Control" not in (extra or {}):
                self.send_header("Cache-Control", "no-store")
            for k, v in (extra or {}).items():
                if isinstance(v, (list, tuple)):
                    for item in v:
                        self.send_header(k, item)
                else:
                    self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)

        def _secure_cookies(self) -> bool:
            # Plain ThreadingHTTPServer is HTTP; WWW TLS terminators set this.
            return self.headers.get("X-Forwarded-Proto", "").lower() == "https"

        def _set_auth_cookies(self, *, seat: str | None = None,
                              claim_id: str | None = None,
                              include_token: bool = True,
                              role: str | None = None,
                              gm: bool | None = None) -> list[str]:
            pairs = []
            clear: list[str] = []
            if include_token:
                token = app.guest_token if (role or self._auth_role()) == "guest" else app.token
                pairs.append((COOKIE, token))
            if seat and claim_id:
                pairs.append((SEAT_COOKIE, seat))
                pairs.append((CLAIM_COOKIE, claim_id))
            if gm is True:
                pairs.append((GM_COOKIE, "1"))
            elif gm is False:
                clear.append(GM_COOKIE)
            return app._cookie_header(
                *pairs, secure=self._secure_cookies(), clear=tuple(clear))

        def _json(self, status: int, obj: dict) -> None:
            self._send(status, json.dumps(obj, ensure_ascii=False).encode("utf-8"),
                       "application/json; charset=utf-8")

        def _body(self) -> dict:
            try:
                length = int(self.headers.get("Content-Length") or 0)
            except ValueError:
                length = 0
            # Cap JSON bodies so a forged Content-Length cannot fill memory.
            if length > 1_000_000:
                return {}
            raw = self.rfile.read(length) if length > 0 else b"{}"
            try:
                return json.loads(raw or b"{}")
            except json.JSONDecodeError:
                return {}

        def _studio_reader(self) -> bool:
            """Studio's host reads: like /api/library, any host token; on a
            role-scoped table, only the host."""
            return self._token_ok() and (not app.guest_token or self._is_gm())

        def _studio_body(self) -> dict | None:
            try:
                length = int(self.headers.get("Content-Length") or 0)
            except ValueError:
                length = 0
            if length > studio_web.RELAY_LIMIT:
                return None
            raw = self.rfile.read(length) if length > 0 else b"{}"
            try:
                body = json.loads(raw or b"{}")
            except json.JSONDecodeError:
                return None
            return body if isinstance(body, dict) else None

        def _studio_get(self, route: str, query: dict) -> None:
            if not self._studio_reader():
                self._json(403, {"error": "the host's library is for the host"})
                return
            first = lambda key: (query.get(key) or [""])[0]
            try:
                if route == "scenarios":
                    self._json(200, studio_web.scenario_files())
                elif route == "scenario":
                    self._json(200, studio_web.scenario_file(first("file")))
                elif route == "pack-folder":
                    self._json(200, studio_web.pack_folder(first("path")))
                elif route == "pack-file":
                    self._json(200, studio_web.pack_file(first("path"), first("file")))
                elif route == "rules":
                    self._json(200, studio_web.rules_catalog())
                elif route == "picture":
                    found = studio_web.picture(first("owner"), first("name"), first("path"))
                    if found is None:
                        self._json(404, {"error": "no such picture"})
                    else:
                        self._send(200, found.read_bytes(), studio_web.picture_type(found),
                                   {"Cache-Control": "private, max-age=300"})
                else:
                    self._json(404, {"error": "not found"})
            except (OSError, ValueError) as exc:
                self._json(400, {"error": str(exc)})

        def _studio_post(self, route: str) -> None:
            body = self._studio_body()
            if body is None:
                self._json(400, {"error": "send one JSON object"})
                return
            if route == "platform":
                try:
                    origin = f"http://{self.headers.get('Host') or '127.0.0.1'}"
                    self._json(200, studio_web.relay(body, origin))
                except studio_web.Refused as exc:
                    self._json(403, {"error": str(exc)})
                except OSError:
                    self._json(502, {"error": "the Enedi platform did not answer"})
                return
            if not self._studio_reader():
                self._json(403, {"error": "the host's library is for the host"})
                return
            if studio_web.writes(route, body) and not self._is_gm():
                self._json(403, {"error": "open the table's /gm page to change the host's files"})
                return
            payload = body.get("payload")
            try:
                if route == "catalog":
                    result = studio_web.catalog(str(body.get("action") or ""), payload)
                elif route == "author":
                    result = studio_web.author(body)
                elif route == "pack":
                    result = studio_web.pack(str(body.get("action") or ""), payload)
                elif route == "create-scenario":
                    result = studio_web.create_scenario(body)
                elif route == "scenario":
                    result = studio_web.write_scenario(body)
                else:
                    self._json(404, {"error": "not found"})
                    return
            except (OSError, ValueError) as exc:
                self._json(400, {"error": str(exc)})
                return
            self._send(200, json.dumps(result, ensure_ascii=False).encode("utf-8"),
                       "application/json; charset=utf-8")

        def _send_studio_file(self, root: Path, path: str) -> bool:
            """Studio's browser code and fonts: static, so served without the table token.
            Browsers revalidate by ETag and get the wasm gzipped when they accept it."""
            name = path.lstrip("/")
            if not (name in ("app.js", "app_bg.wasm") or name.startswith("snippets/")
                    or re.fullmatch(r"[A-Za-z0-9-]+\.ttf", name)):
                return False
            mime = _STUDIO_FILES.get(Path(name).suffix)
            target = (root / name).resolve()
            if mime is None or root.resolve() not in target.parents or not target.is_file():
                self._send(404, b"not found", "text/plain; charset=utf-8")
                return True
            stat = target.stat()
            etag = f'"{stat.st_mtime_ns:x}-{stat.st_size:x}"'
            headers = {"Cache-Control": "no-cache", "ETag": etag, "Vary": "Accept-Encoding"}
            if self.headers.get("If-None-Match") == etag:
                self.send_response(304)
                for key, value in headers.items():
                    self.send_header(key, value)
                self.end_headers()
                return True
            if "gzip" in self.headers.get("Accept-Encoding", "") and Path(name).suffix != ".ttf":
                headers["Content-Encoding"] = "gzip"
                self._send(200, _gzipped(target, etag), mime, headers)
            else:
                self._send(200, target.read_bytes(), mime, headers)
            return True

        # -- routes --
        def do_GET(self) -> None:  # noqa: N802
            parsed = urlparse(self.path)
            if parsed.path in ("/favicon.ico", "/favicon.svg"):
                icon = WEB_DIR / "favicon.svg"
                if not icon.is_file():
                    self._send(404, b"missing icon", "text/plain; charset=utf-8")
                    return
                self._send(200, icon.read_bytes(), "image/svg+xml")
                return
            font_name = parsed.path.removeprefix("/fonts/")
            if parsed.path.startswith("/fonts/") and font_name in FONT_FILES:
                font = FONT_DIR / font_name
                if not font.is_file():
                    self._send(404, b"missing font", "text/plain; charset=utf-8")
                    return
                self._send(200, font.read_bytes(), FONT_FILES[font_name])
                return
            studio_web = paths.studio_web_dir()
            if studio_web is not None and self._send_studio_file(studio_web, parsed.path):
                return
            if parsed.path.startswith("/api/object/"):
                self._platform_object("GET")
                return
            if parsed.path == "/api/protocol":
                # Keep these numbers with core/src/protocol.rs.
                self._json(200, {"schema": 1, "client": 1})
                return
            if parsed.path.startswith("/pkg/"):
                name = parsed.path[len("/pkg/") :]
                if re.fullmatch(r"[A-Za-z0-9._-]+", name):
                    target = WEB_DIR / "pkg" / name
                    mime = {
                        ".js": "text/javascript; charset=utf-8",
                        ".wasm": "application/wasm",
                    }.get(target.suffix)
                    if mime and target.is_file():
                        self._send(200, target.read_bytes(), mime)
                        return
                self._send(404, b"not found", "text/plain; charset=utf-8")
                return
            if parsed.path == "/boot.js":
                boot = WEB_DIR / "boot.js"
                if boot.is_file():
                    self._send(200, boot.read_bytes(), "text/javascript; charset=utf-8")
                    return
            if parsed.path == "/api/turn-status":
                if not self._token_ok():
                    self._json(403, {"error": "join the table first"})
                else:
                    self._json(200, {"pending": app.turn_pending.is_set()})
                return
            # Two faces of the same world: the player console (the phone) and the
            # GM master screen (the PC). Both are token-gated; the engine is shared.
            page = {
                "/": app._load_index(),
                "/play": app._load_index(),
                "/console": app._load_index(),
                "/join": app._load_page("join.html"),
                "/gm": app._load_gm(),
                "/edit": app._load_editor(),
                "/app": app._load_page("app.html"),
                "/studio": app._load_page("app.html"),
                "/rules": app._load_page("rules.html"),
                "/ui.js": app._load_page("ui.js"),
                "/dice.js": app._load_page("dice.js"),
                "/commands.js": app._load_page("commands.js"),
                "/tokens.css": app._load_page("tokens.css"),
                "/ui.css": app._load_page("ui.css"),
                "/qr.js": app._load_page("qr.js"),
                "/qrcode-lib.min.js": app._load_page("qrcode-lib.min.js"),
                "/design_mode.js": app._load_page("design_mode.js"),
                "/chargen.js": app._load_page("chargen.js"),
                "/classic": app._load_index(),
                "/classic/gm": app._load_gm(),
            }.get(parsed.path)
            if studio_web is not None and parsed.path in _STUDIO_PAGES:
                page = (studio_web / "index.html").read_text(encoding="utf-8")
            if page is not None:
                is_asset = parsed.path.endswith(".js") or parsed.path.endswith(".css")
                supplied = (parse_qs(parsed.query).get("k") or [None])[0]
                # Static CSS/JS must load without the table cookie — otherwise the
                # first paint races Set-Cookie and ships an unstyled shell.
                supplied_role = self._auth_role(supplied) if supplied else None
                role = supplied_role or self._auth_role()
                if not is_asset and not role:
                    self._send(403, b"Open the tokenised URL printed by the server "
                                    b"(it contains ?k=...).", "text/plain; charset=utf-8")
                    return
                if app.guest_token and parsed.path in _GM_PATHS and role != "host":
                    self._send(403, b"Open this page with the host credential.", "text/plain; charset=utf-8")
                    return
                extra = {}
                cookies = []
                if supplied_role and not is_asset:
                    cookies.extend(self._set_auth_cookies(include_token=True, role=supplied_role))
                # Solo tables auto-bind the only party seat on first open.
                if not is_asset and role and (not app.guest_token or role == "host"):
                    with app.lock:
                        solo = app.seats.auto_solo(app.engine.campaign)
                        if solo is not None and not self._seat_claim()[0]:
                            if app.attach_connection(solo.seat_id).get("ok"):
                                app.record_host_claim(solo.seat_id)
                                cookies.extend(self._set_auth_cookies(
                                    seat=solo.seat_id, claim_id=solo.claim_id,
                                    include_token=False))
                # Role cookie: /gm and /edit mark the host; player faces clear it
                # so a prior master-screen visit cannot leak GM APIs to a phone.
                if not is_asset and role:
                    if parsed.path in _GM_PATHS:
                        cookies.extend(self._set_auth_cookies(
                            include_token=False, gm=True))
                    elif parsed.path in _PLAYER_PATHS:
                        cookies.extend(self._set_auth_cookies(
                            include_token=False, gm=False))
                if cookies:
                    extra["Set-Cookie"] = cookies
                if parsed.path.endswith(".js"):
                    mime = "text/javascript; charset=utf-8"
                elif parsed.path.endswith(".css"):
                    mime = "text/css; charset=utf-8"
                else:
                    mime = "text/html; charset=utf-8"
                self._send(200, page.encode("utf-8"), mime, extra)
                return
            if parsed.path.startswith("/audio/"):
                if not self._token_ok():
                    self._send(403, b"unauthorized", "text/plain; charset=utf-8")
                    return
                found = resolve_loop(app.scenario_path, unquote(parsed.path[len("/audio/"):]))
                if found is None:
                    self._json(404, {"error": "no such loop"})
                    return
                self._send(200, found.read_bytes(), content_type(found.name))
                return
            if parsed.path.startswith("/portrait/"):
                if not self._token_ok():
                    self._send(403, b"unauthorized", "text/plain; charset=utf-8")
                    return
                found = resolve_portrait(
                    app.scenario_path, unquote(parsed.path[len("/portrait/"):]))
                if found is None:
                    self._json(404, {"error": "no such portrait"})
                    return
                self._send(200, found.read_bytes(), portrait_content_type(found.name))
                return
            if parsed.path == "/healthz":
                self._json(200, {"ok": True})
                return
            if parsed.path == "/api/scenario":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                if app.guest_token and not self._is_gm():
                    self._json(403, {"error": "scenario documents are for the host"})
                    return
                with app.lock:
                    try:
                        doc = read_document(app.scenario_path)
                    except (OSError, ValueError) as e:
                        self._json(400, {"error": str(e)})
                        return
                    checked = check_document(doc)
                    self._json(200, {"document": doc, "revision": document_revision(
                        app.scenario_path, doc), **checked})
                return
            if parsed.path == "/api/assets":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                if app.guest_token and not self._is_gm():
                    self._json(403, {"error": "the asset library is for the host"})
                    return
                self._json(200, assets_payload())
                return
            if parsed.path == "/api/library":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                if app.guest_token and not self._is_gm():
                    self._json(403, {"error": "the table library is for the host"})
                    return
                with app.lock:
                    self._json(200, app.library_payload(self.headers.get("Host", "")))
                return
            if parsed.path == "/api/rulesets":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                self._json(200, rulesets_payload())
                return
            if parsed.path == "/api/stream":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                revision = int(getattr(app, "state_revision", 1) or 1)
                event = table_host.stream_event(revision)
                self._send(
                    200,
                    event.encode("utf-8"),
                    "text/event-stream",
                    self._revision_headers(revision),
                )
                return
            if parsed.path == "/api/state":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                with readable_state() as view:
                    revision = int(getattr(app, "state_revision", 1) or 1)
                    rev_headers = self._revision_headers(revision)
                    seat_id, _ = self._seat_claim(view)
                    cookies = []
                    host = self._is_gm(view)
                    screen = self._gm_screen(view)
                    if not seat_id and view is app and (host or not app.guest_token):
                        solo = app.seats.auto_solo(app.engine.campaign)
                        if solo is not None and app.attach_connection(solo.seat_id).get("ok"):
                            app.record_host_claim(solo.seat_id)
                            cookies = self._set_auth_cookies(
                                seat=solo.seat_id, claim_id=solo.claim_id,
                                include_token=False)
                            seat_id = solo.seat_id
                    # Skip 304 while a turn draft is live or when setting cookies —
                    # content can move under the committed revision until commit ends.
                    if (not app.turn_pending.is_set() and not cookies
                            and self._if_none_match(revision)):
                        self._send(304, b"", "application/json; charset=utf-8",
                                   rev_headers)
                        return
                    if not seat_id and (not host or (app.guest_token and not screen)):
                        lobby = {
                            "ok": True,
                            "seated": False,
                            "join": "/join",
                            "seats": view.seats.roster(
                                view.engine.campaign, reveal_claims=False),
                            "join_url": view.join_url(self.headers.get("Host", "")),
                            "campaign_id": view.engine.campaign.id,
                            "scenario": view.scenario.title,
                            "turn_pending": view is not app,
                            "state_revision": revision,
                        }
                        self._send(
                            200,
                            json.dumps(lobby, ensure_ascii=False).encode("utf-8"),
                            "application/json; charset=utf-8",
                            rev_headers,
                        )
                        return
                    if not seat_id and view is not app and not screen:
                        party = view._party_pcs()
                        if len(party) == 1:
                            seat_id = party[0].id
                    _request_ctx.seat = seat_id
                    _request_ctx.gm = screen or seat_id is None
                    payload = view.state_payload()
                    payload["turn_pending"] = view is not app
                    payload["state_revision"] = revision
                    # Only the host context (unseated + dm_gm / solo) sees every sheet.
                    if getattr(_request_ctx, "gm", False):
                        payload["party_sheets"] = [
                            view._pc_sheet_public(e) for e in view._party_pcs()
                        ]
                        payload["join_url"] = view.join_url(
                            self.headers.get("Host", ""))
                    extra = dict(rev_headers)
                    if cookies:
                        extra["Set-Cookie"] = cookies
                    self._send(
                        200,
                        json.dumps(payload, ensure_ascii=False).encode("utf-8"),
                        "application/json; charset=utf-8",
                        extra,
                    )
                return
            if parsed.path == "/api/gm/world":
                if not self._token_ok() or not self._is_gm():
                    self._json(403, {"error": "the GM screen is for the host"})
                    return
                with readable_state() as view:
                    self._json(200, gm_desk.world(view))
                return
            if parsed.path == "/api/seats":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                with readable_state() as view:
                    payload = view.seats_payload(
                        self.headers.get("Host", ""), gm=self._is_gm(view))
                    payload["access"] = self._auth_role()
                    self._json(200, payload)
                return
            if parsed.path == "/api/audio":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                self._json(200, {"files": list_loops(app.scenario_path)})
                return
            if parsed.path == "/api/portraits":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                self._json(200, {"files": list_portraits(app.scenario_path)})
                return
            if parsed.path == "/api/voice":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                self._json(200, app.transcriber.status())
                return
            if parsed.path.startswith("/api/studio/"):
                self._studio_get(parsed.path.removeprefix("/api/studio/"), parse_qs(parsed.query))
                return
            self._json(404, {"error": "not found"})

        def _platform_object(self, method: str) -> None:
            parsed = urlparse(self.path)
            try:
                length = int(self.headers.get("Content-Length") or 0)
            except ValueError:
                self._json(400, {"error": "The request body was incomplete."})
                return
            if length < 0:
                self._json(400, {"error": "The request body was incomplete."})
                return
            if method != "GET":
                if length > studio_web.MAX_OBJECT_BYTES:
                    self._json(413, {"error": "That request is too large."})
                    return
                try:
                    refused = studio_web.object_signature_refusal(
                        method, parsed.path, parsed.query)
                except studio_web.Refused as exc:
                    self._json(403, {"error": str(exc)})
                    return
                if refused is not None:
                    status, payload, mime = refused
                    self._send(status, payload, mime)
                    return
            body = self.rfile.read(length) if length > 0 and method != "GET" else b""
            try:
                status, payload, mime = studio_web.object_request(
                    method, parsed.path, parsed.query, body)
            except studio_web.Refused as exc:
                self._json(403, {"error": str(exc)})
                return
            self._send(status, payload, mime)

        def do_PUT(self) -> None:  # noqa: N802
            if urlparse(self.path).path.startswith("/api/object/"):
                self._platform_object("PUT")
                return
            self._json(404, {"error": "not found"})

        def do_POST(self) -> None:  # noqa: N802
            if urlparse(self.path).path.startswith("/api/object/"):
                self._platform_object("PUT")
                return
            if not self._token_ok():
                self._json(403, {"error": "unauthorized"})
                return
            path = urlparse(self.path).path
            # Studio's browser build: host tools and the platform relay run
            # outside the engine lock, like uploads.
            if path == "/api/platform" or path.startswith("/api/studio/"):
                self._studio_post(path.removeprefix("/api/studio/").removeprefix("/api/"))
                return
            # Voice and place-loops are raw audio, not JSON, and stay outside the
            # engine lock so a long upload never stalls a roll.
            if path == "/api/audio":
                if app.guest_token and not self._is_gm():
                    self._json(403, {"error": "asset uploads are for the host"})
                    return
                name = (parse_qs(urlparse(self.path).query).get("name") or [""])[0]
                try:
                    length = int(self.headers.get("Content-Length") or 0)
                except ValueError:
                    length = 0
                if length <= 0:
                    self._json(400, {"error": "the file was empty"})
                    return
                from .audio import MAX_LOOP_BYTES
                if length > MAX_LOOP_BYTES:
                    self._json(413, {"error": "that loop is too large (24 MB max)"})
                    return
                raw = self.rfile.read(length)
                try:
                    saved = store_loop(app.scenario_path, unquote(name), raw)
                except ValueError as e:
                    self._json(400, {"error": str(e)})
                    return
                self._json(200, saved)
                return
            if path == "/api/portraits":
                if app.guest_token and not self._is_gm():
                    self._json(403, {"error": "asset uploads are for the host"})
                    return
                name = (parse_qs(urlparse(self.path).query).get("name") or [""])[0]
                try:
                    length = int(self.headers.get("Content-Length") or 0)
                except ValueError:
                    length = 0
                if length <= 0:
                    self._json(400, {"error": "the file was empty"})
                    return
                from .portraits import MAX_PORTRAIT_BYTES
                if length > MAX_PORTRAIT_BYTES:
                    self._json(413, {"error": "that portrait is too large (8 MB max)"})
                    return
                raw = self.rfile.read(length)
                try:
                    saved = store_portrait(app.scenario_path, unquote(name), raw)
                except ValueError as e:
                    self._json(400, {"error": str(e)})
                    return
                self._json(200, saved)
                return
            if path == "/api/transcribe":
                try:
                    length = int(self.headers.get("Content-Length") or 0)
                except ValueError:
                    length = 0
                if length <= 0:
                    self._json(400, {"ok": False, "error": "the recording was empty"})
                    return
                if length > MAX_AUDIO_BYTES:
                    self._json(413, {"ok": False,
                                     "error": "that recording is too long (5 minutes max)"})
                    return
                raw = self.rfile.read(length)
                result = app.transcriber.transcribe_bytes(
                    raw, self.headers.get("Content-Type", ""))
                self._json(200 if result.get("ok") else 400, result)
                return
            body = self._body()
            seat_id, _claim = self._seat_claim()
            _request_ctx.connection_id = seat_id or TABLE_CONNECTION
            _request_ctx.command = body
            with app.lock:
                try:
                    if path == "/api/seats/claim":
                        seat = str(body.get("seat") or "").strip()
                        reclaim = None
                        cur_seat, cur_claim = self._seat_claim()
                        if app.guest_token and cur_seat and cur_seat != seat:
                            self._json(409, {"error": "release your current seat before changing seats"})
                            return
                        if cur_seat == seat:
                            reclaim = cur_claim
                        elif body.get("resume") is True and (
                                not app.guest_token or self._auth_role() == "host"):
                            # A solo host relaunching loses its claim cookie; the seat is still theirs.
                            held = app.seats.claims.get(seat)
                            reclaim = held.claim_id if held is not None else None
                        ok, err, claimed = app.claim_seat(
                            seat, reclaim_id=reclaim,
                            label=str(body.get("label") or "").strip())
                        if not ok:
                            status = 409 if err == "seat taken" else 400
                            self._json(status, {"error": err, "seats": app.seats.roster(
                                app.engine.campaign)})
                            return
                        cookies = self._set_auth_cookies(
                            seat=claimed["seat"], claim_id=claimed["claim_id"],
                            include_token=True)
                        _request_ctx.seat = claimed["seat"]
                        _request_ctx.gm = False
                        payload = {
                            "ok": True,
                            "seat": claimed["seat"],
                            "name": claimed["name"],
                            "state": app.state_payload(),
                            "seats": app.seats.roster(app.engine.campaign),
                        }
                        self._send(
                            200,
                            json.dumps(payload, ensure_ascii=False).encode("utf-8"),
                            "application/json; charset=utf-8",
                            {"Set-Cookie": cookies},
                        )
                        return
                    if path == "/api/seats/release":
                        seat = str(body.get("seat") or "")
                        own_seat, _ = self._seat_claim()
                        if not self._is_gm() and not (app.guest_token and own_seat and own_seat == seat):
                            self._json(403, {"error": "open /gm to free seats"})
                            return
                        ok, err = app.release_seat(seat)
                        if not ok:
                            self._json(400, {"error": err})
                            return
                        self._json(200, {
                            "ok": True,
                            "seats": app.seats.roster(app.engine.campaign),
                        })
                        return
                    _GM_MUTATIONS = (
                        "/api/scenario", "/api/scenario/assist",
                        "/api/launch", "/api/reset",
                        "/api/invite/rotate",
                        "/api/ruleset", "/api/ruleset/assist", "/api/ruleset/delete",
                        "/api/ruleset/check", "/api/ruleset/preview",
                        "/api/gm/act",
                    )
                    # Player mutations need a claimed seat when the table is multi-seat.
                    manual_gm_turn = path == "/api/turn" and app.session.manual and self._gm_screen()
                    if manual_gm_turn:
                        self._bind_ctx(gm=True)
                    elif path.startswith("/api/") and path not in (
                        *_GM_MUTATIONS,
                        "/api/seats/claim", "/api/seats/release",
                    ):
                        if not self._player_ready():
                            self._json(403, {
                                "error": "claim a seat at /join before playing",
                                "join": "/join",
                                "seats": app.seats.roster(app.engine.campaign),
                            })
                            return
                    elif path in _GM_MUTATIONS:
                        if not self._is_gm():
                            self._json(403, {
                                "error": "Open the GM desk (/gm) to change this party table.",
                            })
                            return
                        self._bind_ctx(gm=True)
                    if path == "/api/scenario":
                        posted = body.get("document")
                        dry = bool(body.get("dry"))
                        try:
                            current = read_document(app.scenario_path)
                            revision = document_revision(app.scenario_path, current)
                            if body.get("revision") != revision:
                                self._json(409, {
                                    "error": "The scenario changed. Copy any unsaved edits, then reopen the editor.",
                                })
                                return
                            if dry:
                                if not isinstance(posted, dict):
                                    self._json(400, {"error": "the editor sent no scenario"})
                                    return
                                from .author import _merge
                                merged = _merge(current, posted)
                                self._json(200, {"document": merged, **check_document(merged)})
                                return
                            saved = save_document(app.scenario_path, posted, expected_revision=revision)
                        except RevisionConflict as e:
                            self._json(409, {"error": str(e)})
                            return
                        except (OSError, ValueError, RuntimeError) as e:
                            self._json(400, {"error": str(e)})
                            return
                        if not saved.get("ok"):
                            self._json(400, saved)
                            return
                        app.scenario = load_scenario(app.scenario_path)
                        saved["revision"] = document_revision(app.scenario_path, app.scenario.raw)
                        app.scenario_revision = saved["revision"]
                        try:
                            app.store.upsert_scenario_version(
                                app.scenario.id, app.scenario.raw, source="save",
                            )
                        except Exception:
                            pass
                        app.session.scenario = app.scenario
                        if app.session.gm is not None:
                            from .gm import system_for
                            app.session.gm.scenario = app.scenario
                            app.session.gm.system = system_for(app.scenario)
                        self._json(200, saved)
                        return
                    if path == "/api/scenario/assist":
                        # Propose → validate → optional commit; same check/save as Save.
                        ops = body.get("ops")
                        commit = bool(body.get("commit"))
                        try:
                            current = read_document(app.scenario_path)
                            revision = document_revision(app.scenario_path, current)
                            if body.get("revision") is not None and body.get("revision") != revision:
                                self._json(409, {
                                    "error": "The scenario changed. Copy any unsaved edits, then reopen the editor.",
                                })
                                return
                            result = apply_scenario_ops(
                                ops,
                                path=app.scenario_path,
                                commit=commit,
                                expected_revision=revision if commit else None,
                            )
                        except RevisionConflict as e:
                            self._json(409, {"error": str(e)})
                            return
                        except (OSError, ValueError, RuntimeError) as e:
                            self._json(400, {"error": str(e)})
                            return
                        if commit and result.get("ok"):
                            app.scenario = load_scenario(app.scenario_path)
                            result["revision"] = document_revision(
                                app.scenario_path, app.scenario.raw)
                            app.scenario_revision = result["revision"]
                            app.session.scenario = app.scenario
                            if app.session.gm is not None:
                                from .gm import system_for
                                app.session.gm.scenario = app.scenario
                                app.session.gm.system = system_for(app.scenario)
                        if commit and not result.get("ok"):
                            self._json(400, result)
                            return
                        self._json(200, result)
                        return
                    if path == "/api/turn":
                        text = str(body.get("text") or "").strip()
                        if not text:
                            self._json(400, {"error": "say what you do"})
                            return
                        if len(text) > 4000:
                            self._json(400, {"error": "that message is too long"})
                            return
                        action = (
                            App.turn
                            if player_turn_uses_session(
                                app, text, gm_screen=manual_gm_turn
                            )
                            else App.player_message
                        )
                        self._json(200, app.commit_action(action, text))
                        return
                    if path == "/api/gm/act":
                        app.gm_desk()
                        try:
                            result = app.commit_action(
                                App.gm_act, body if isinstance(body, dict) else {})
                        except (EngineError, ValueError, TypeError) as e:
                            self._json(400, {"error": str(e)})
                            return
                        self._json(200, {"ok": True, "result": result,
                                         "message": result.get("message", "")})
                        return
                    if path == "/api/act":
                        ok, err, payload = app.commit_action(
                            App.run_act, body if isinstance(body, dict) else {},
                            player_only=self._auth_role() == "guest",
                        )
                        if not ok:
                            self._json(400, {"error": err or "act failed", "state": payload})
                        else:
                            self._json(200, payload)
                        return
                    if path == "/api/cure":
                        try:
                            state = app.commit_action(App._logged_engine_result, Engine.cure_ailment,
                                                      str(body.get("id") or ""))
                        except EngineError as e:
                            self._json(400, {"error": str(e), "state": app.state_payload()})
                            return
                        self._json(200, state)
                        return
                    if path == "/api/round":
                        self._json(200, app.commit_action(App.roll_round))
                        return
                    if path == "/api/use":
                        item = str(body.get("item") or "").strip()
                        ability = str(body.get("ability") or "").strip()
                        if not item or not ability:
                            self._json(400, {"error": "item and ability are required"})
                            return
                        target = body.get("target") or None
                        spend = body.get("spend") if isinstance(body.get("spend"), dict) else None
                        ok, err = app.commit_action(App.use_ability, item, ability, target, spend)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/equip":
                        item = str(body.get("item") or "").strip()
                        if not item:
                            self._json(400, {"error": "an item is required"})
                            return
                        replace = str(body.get("replace") or "").strip() or None
                        ok, err = app.commit_action(App.equip, item, replace)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/unequip":
                        item = str(body.get("item") or "").strip()
                        if not item:
                            self._json(400, {"error": "an item is required"})
                            return
                        ok, err = app.commit_action(App.unequip, item)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/strike":
                        target = str(body.get("target") or "").strip()
                        if not target:
                            self._json(400, {"error": "a target is required"})
                            return
                        attribute = str(body.get("attribute") or "").strip() or None
                        ok, err = app.commit_action(App.strike, target, attribute)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/improvise":
                        item = str(body.get("item") or "").strip()
                        if not item:
                            self._json(400, {"error": "an item is required"})
                            return
                        ability = str(body.get("ability") or "").strip() or None
                        target = str(body.get("target") or "").strip() or None
                        ok, err = app.commit_action(App.improvise, item, ability, target)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/glance":
                        ok, err = app.commit_action(App.glance)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/look":
                        ok, err = app.commit_action(App.look)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/study":
                        feature = str(body.get("feature") or "barrel").strip() or "barrel"
                        ok, err = app.commit_action(App.study, feature)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/recall":
                        feature = str(body.get("feature") or "barrel").strip() or "barrel"
                        ok, err = app.commit_action(App.recall, feature)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/examine":
                        feature = str(body.get("feature") or "").strip()
                        if not feature:
                            self._json(400, {"error": "a place is required"})
                            return
                        ok, err = app.commit_action(App.examine, feature)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/read":
                        item = str(body.get("item") or "").strip()
                        if not item:
                            self._json(400, {"error": "an item is required"})
                            return
                        ok, err = app.commit_action(App.read, item)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/journal/review":
                        entry_id = str(body.get("id") or "").strip()
                        if not entry_id:
                            self._json(400, {"error": "an entry is required"})
                            return
                        ok, err = app.commit_action(App.review_journal, entry_id)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/talk":
                        topic = str(body.get("topic") or "").strip()
                        if not topic:
                            self._json(400, {"error": "a topic is required"})
                            return
                        ability = str(body.get("ability") or "").strip() or None
                        ok, err = app.commit_action(App.talk, topic, ability)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/move":
                        location = str(body.get("location") or "").strip()
                        if not location:
                            self._json(400, {"error": "a location is required"})
                            return
                        ok, err = app.commit_action(App.move, location)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/force-exit":
                        location = str(body.get("location") or "").strip()
                        if not location:
                            self._json(400, {"error": "a location is required"})
                            return
                        spend = body.get("spend") if isinstance(body.get("spend"), dict) else None
                        ok, err = app.commit_action(App.force_exit, location, spend)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/depart":
                        ok, err = app.commit_action(App.depart)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/take":
                        item = str(body.get("item") or "").strip()
                        if not item:
                            self._json(400, {"error": "an item is required"})
                            return
                        ok, err = app.commit_action(App.take, item)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/character/check":
                        sheet = body.get("sheet")
                        if not isinstance(sheet, dict):
                            self._json(400, {"error": "a sheet is required"})
                            return
                        roll = str(body.get("roll") or "").strip() or None
                        rev = body.get("rev") if isinstance(body.get("rev"), int) else 0
                        self._json(200, app.check_character(sheet, roll, rev))
                        return
                    if path == "/api/character/choose":
                        mode = str(body.get("mode") or "").strip()
                        sheet = body.get("sheet") if isinstance(body.get("sheet"), dict) else None
                        ok, err = app.commit_action(App.choose_character, mode,
                                                    str(body.get("id") or ""), sheet)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/character":
                        hp = body.get("hp")
                        sanity = body.get("sanity")
                        if body.get("skip"):
                            ok, err = app.commit_action(App.keep_dice, hp, sanity)
                        else:
                            dice = body.get("dice")
                            if not isinstance(dice, list):
                                self._json(400, {"error": "dice are required"})
                                return
                            ok, err = app.commit_action(App.forge_dice, dice, hp, sanity)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/upgrade":
                        die = body.get("die")
                        face = body.get("face")
                        attribute = str(body.get("attribute") or "").strip()
                        if die is None or face is None or not attribute:
                            self._json(400, {"error": "die, face, and attribute are required"})
                            return
                        try:
                            state = app.commit_action(App._logged_engine_result, Engine.spend_face_point,
                                                      die, int(face), attribute)
                        except EngineError as e:
                            self._json(400, {"error": str(e), "state": app.state_payload()})
                            return
                        self._json(200, state)
                        return
                    if path == "/api/quilp":
                        try:
                            state = app.commit_action(App._logged_engine_result, Engine.complete_quilp_bargain)
                        except EngineError as e:
                            self._json(400, {"error": str(e), "state": app.state_payload()})
                            return
                        self._json(200, state)
                        return
                    if path == "/api/react":
                        reaction = str(body.get("reaction") or "").strip()
                        if not reaction:
                            self._json(400, {"error": "a reaction is required"})
                            return
                        ok, err = app.commit_action(App.react, reaction)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/resolve":
                        ok, err = app.commit_action(App.resolve_attack)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/reset":
                        self._json(200, app.reset())
                        return
                    if path == "/api/invite/rotate":
                        # Host-only: mint (or replace) the guest join credential.
                        token = app.rotate_guest_invite()
                        self._json(200, {
                            "ok": True,
                            "guest_token": token,
                            "join_url": app.join_url(self.headers.get("Host", "")),
                            "state_revision": app.state_revision,
                        })
                        return
                    if path == "/api/pack":
                        try:
                            self._json(200, pack_request(body))
                        except (OSError, ValueError) as exc:
                            self._json(400, {"error": str(exc)})
                        return
                    if path == "/api/launch":
                        ok, err = app.launch(str(body.get("file") or ""),
                                             fresh=body.get("fresh") is not False)
                        if not ok:
                            self._json(400, {"error": err})
                        else:
                            self._json(200, app.library_payload(self.headers.get("Host", "")))
                        return
                    if path in ("/api/ruleset/check", "/api/ruleset/preview"):
                        try:
                            if path.endswith("/check"):
                                result = kernels.validate(body.get("kernels"))
                            else:
                                face = body.get("face", 1)
                                if type(face) is not int:
                                    raise ValueError("face: expected an integer")
                                result = kernels.preview(
                                    body.get("kernels"), body.get("action"), face,
                                    balances=body.get("balances"),
                                    hands=body.get("hands"),
                                    tracks=body.get("tracks"),
                                )
                        except ValueError as exc:
                            self._json(400, {"error": str(exc)})
                        else:
                            self._json(200, {"ok": True, "result": result})
                        return
                    if path == "/api/ruleset/delete":
                        try:
                            delete_profile(str(body.get("id") or ""),
                                           expected_revision=body.get("revision"))
                        except ValueError as exc:
                            self._json(400, {"error": str(exc)})
                        else:
                            self._json(200, rulesets_payload())
                        return
                    if path == "/api/ruleset":
                        try:
                            profile = save_profile(body.get("profile") if isinstance(body.get("profile"), dict) else body)
                        except ValueError as exc:
                            self._json(400, {"error": str(exc)})
                        else:
                            self._json(200, {"ok": True, "profile": profile})
                        return
                    if path == "/api/ruleset/assist":
                        # Propose → validate → optional commit; same save_profile as Save.
                        ops = body.get("ops")
                        commit = bool(body.get("commit"))
                        ruleset_id = str(
                            body.get("id") or body.get("ruleset") or ""
                        ).strip().lower()
                        try:
                            result = apply_ruleset_ops(
                                ops,
                                ruleset_id=ruleset_id or None,
                                profile=body.get("profile") if isinstance(body.get("profile"), dict) else None,
                                commit=commit,
                            )
                        except (OSError, ValueError, RuntimeError) as e:
                            self._json(400, {"error": str(e)})
                            return
                        if commit and not result.get("ok"):
                            self._json(400, result)
                            return
                        self._json(200, result)
                        return
                    self._json(404, {"error": "not found"})
                except NoSession as refused:
                    self._json(400, _client_refusal(refused.body))
                except Exception as e:  # a bug, not a rejected action
                    traceback.print_exc()
                    self._json(500, {"error": "server error"})

        def log_message(self, fmt: str, *args) -> None:
            # Keep the terminal readable: one line per request, no timestamps.
            sys.stderr.write("  %s\n" % (fmt % args))

    httpd = ThreadingHTTPServer((host, port), Handler)
    app.listen_port = int(httpd.server_address[1])
    return httpd


def player_turn_uses_session(app: App, text: str, *, gm_screen: bool) -> bool:
    """A human-GM player line stays chat unless it names a Frame move."""
    if not app.session.manual or gm_screen:
        return True
    if app.engine.supports_quorum:
        from .quorum_intent import quorum_line_names_move
        return quorum_line_names_move(text, app.engine)
    return False


# --------------------------------------------------------------------------- #
# Entry point
# --------------------------------------------------------------------------- #
def lan_ips() -> list[str]:
    return table_host.lan_ips()


def build_app(scenario_path: str, *, db: str = ":memory:", campaign_id: str = "solo",
              provider: Provider | None = None, seed: int | None = None,
              reset: bool = False, token: str | None = None,
              transcriber=None, public_url: str | None = None, manual: bool = False,
              guest_token: str | None = None, validate: bool = False,
              force: bool = False, play_source: str = "human",
              deterministic: bool = True) -> App:
    scenario = load_scenario(scenario_path)
    store = StateStore(db)
    base_campaign = campaign_id
    if reset:
        campaign_id = f"{campaign_id}-{time.strftime('%Y%m%d-%H%M%S')}-{secrets.token_hex(2)}"
    else:
        campaign_id = store.campaign_head(base_campaign, scenario.id) or campaign_id
    try:
        campaign = store.load_campaign(campaign_id)
    except KeyError:
        campaign = None
    if campaign is not None and campaign.scenario_id != scenario.id:
        campaign_id = f"{base_campaign}-{secrets.token_hex(6)}"
        campaign = None
    if validate:
        issues = scenario.validate(campaign=campaign)
        if issues and not force:
            store.close()
            raise ValueError(f"Scenario {scenario.id!r} has unresolved issues:\n  - " +
                             "\n  - ".join(issues))
        if issues:
            print(f"[warning] running with {len(issues)} unresolved issue(s)")
    abs_path = os.path.abspath(scenario_path)
    if campaign is None:
        if deterministic and seed is None:
            seed = secrets.randbelow(2**31 - 1) + 1
        campaign = scenario.build_campaign(campaign_id, seed=seed if deterministic else None)
        _stamp_campaign_provenance(
            campaign, store, scenario, seed=seed, play_source=play_source,
            deterministic=deterministic, scenario_path=abs_path,
        )
        seed = campaign.seed
        store.create_campaign(campaign, head_slot=base_campaign)
    else:
        store.set_campaign_head(base_campaign, scenario.id, campaign.id)
    engine = Engine(
        campaign, store=store,
        roller=Roller(seed=seed) if deterministic else Roller(),
    )
    prov = provider or build_provider(None)
    app = App(scenario, engine, store, prov, token or secrets.token_urlsafe(6),
              base_campaign, seed, transcriber=transcriber, public_url=public_url, manual=manual,
              guest_token=guest_token, play_source=play_source, deterministic=deterministic)
    app.scenario_path = abs_path
    app.scenario_revision = document_revision(app.scenario_path, scenario.raw)
    if reset:
        app.seats.clear()
    return app


def _catalog_bind(seat: str, gm: bool) -> None:
    """The native host already authenticated this seat. Bind it for the builtin."""
    _request_ctx.connection_id = TABLE_CONNECTION
    _request_ctx.seat = seat or None
    _request_ctx.gm = bool(gm)
    _request_ctx.command = None


def _catalog_state(app: App, seat: str, gm: bool) -> dict:
    _catalog_bind(seat, gm)
    if not seat and not gm:
        party = app._party_pcs()
        return {
            "ok": True,
            "campaign_id": app.engine.campaign.id,
            "scenario": app.scenario.title,
            "scenario_id": app.scenario.id,
            "seated": False,
            "seat": None,
            "party": app._public_party(),
            "seats": [
                {"id": row["id"], "name": row["name"], "open": row["open"],
                 "filled": row["filled"], "label": row["name"]}
                for row in app._public_party()
            ],
            "status": app.engine.campaign.status,
        }
    if not seat and gm and app._party_pcs():
        _request_ctx.seat = app._party_pcs()[0].id
    payload = app.state_payload()
    if gm:
        payload["party_sheets"] = [app._pc_sheet_public(e) for e in app._party_pcs()]
    return payload


class ModelSilent(Exception):
    """The model did not answer, so the turn is not saved."""


def _answered_turn(app: App, text: str) -> dict:
    state = app.turn(text)
    rejections = app.session.turns[-1].rejections if app.session.turns else []
    if any((row.get("action") or {}).get("type") == "provider" for row in rejections):
        # The provider's own words can quote the request, so they stay here.
        raise ModelSilent(
            f"{getattr(app.provider, 'model', '') or 'The model'} did not answer, so nothing "
            "happened. Check the model in Studio's settings, then try again.")
    return state


def catalog_dispatch(app: App, request: dict) -> tuple[int, dict]:
    """One catalogue desk request. Python builtins decide the outcome."""
    method = str(request.get("method") or "GET").upper()
    path = str(request.get("path") or "")
    seat = str(request.get("seat") or "")
    gm = bool(request.get("gm"))
    body = request.get("body") if isinstance(request.get("body"), dict) else {}
    _catalog_bind(seat, gm)
    if method == "GET" and path == "/api/state":
        return 200, _catalog_state(app, seat, gm)
    if method == "GET" and path == "/api/gm/world":
        if not gm:
            return 403, {"error": "the GM screen is for the host"}
        return 200, gm_desk.world(app)
    if method != "POST":
        return 400, {"error": "that catalog action is not on this host"}
    if not seat and not gm:
        return 400, {"error": "claim a seat at /join before playing"}
    if not seat and gm and app._party_pcs():
        _request_ctx.seat = app._party_pcs()[0].id

    def refused(err, state=None):
        payload = state if isinstance(state, dict) else app.state_payload()
        return 400, {"error": err or "act failed", "state": payload}

    if path == "/api/glance":
        ok, err = app.commit_action(App.glance)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/look":
        ok, err = app.commit_action(App.look)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/take":
        item = str(body.get("item") or "").strip()
        if not item:
            return 400, {"error": "an item is required"}
        ok, err = app.commit_action(App.take, item)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/strike":
        target = str(body.get("target") or "").strip()
        if not target:
            return 400, {"error": "a target is required"}
        attribute = str(body.get("attribute") or "").strip() or None
        ok, err = app.commit_action(App.strike, target, attribute)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/character/check":
        sheet = body.get("sheet")
        if not isinstance(sheet, dict):
            return 400, {"error": "a sheet is required"}
        roll = str(body.get("roll") or "").strip() or None
        rev = body.get("rev") if isinstance(body.get("rev"), int) else 0
        return 200, app.check_character(sheet, roll, rev)
    if path == "/api/character/choose":
        mode = str(body.get("mode") or "").strip()
        sheet = body.get("sheet") if isinstance(body.get("sheet"), dict) else None
        ok, err = app.commit_action(
            App.choose_character, mode, str(body.get("id") or ""), sheet
        )
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/character":
        hp = body.get("hp")
        sanity = body.get("sanity")
        if body.get("skip"):
            ok, err = app.commit_action(App.keep_dice, hp, sanity)
        else:
            dice = body.get("dice")
            if not isinstance(dice, list):
                return 400, {"error": "dice are required"}
            ok, err = app.commit_action(App.forge_dice, dice, hp, sanity)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/round":
        return 200, app.commit_action(App.roll_round)
    if path == "/api/equip":
        item = str(body.get("item") or "").strip()
        if not item:
            return 400, {"error": "an item is required"}
        ok, err = app.commit_action(App.equip, item)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/unequip":
        item = str(body.get("item") or "").strip()
        if not item:
            return 400, {"error": "an item is required"}
        ok, err = app.commit_action(App.unequip, item)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/examine":
        feature = str(body.get("feature") or "").strip()
        if not feature:
            return 400, {"error": "a place is required"}
        ok, err = app.commit_action(App.examine, feature)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/study":
        feature = str(body.get("feature") or "barrel").strip() or "barrel"
        ok, err = app.commit_action(App.study, feature)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/recall":
        feature = str(body.get("feature") or "barrel").strip() or "barrel"
        ok, err = app.commit_action(App.recall, feature)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/talk":
        topic = str(body.get("topic") or "").strip()
        if not topic:
            return 400, {"error": "a topic is required"}
        ability = str(body.get("ability") or "").strip() or None
        ok, err = app.commit_action(App.talk, topic, ability)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/move":
        location = str(body.get("location") or "").strip()
        if not location:
            return 400, {"error": "a location is required"}
        ok, err = app.commit_action(App.move, location)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/react":
        reaction = str(body.get("reaction") or "").strip()
        if not reaction:
            return 400, {"error": "a reaction is required"}
        ok, err = app.commit_action(App.react, reaction)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/resolve":
        ok, err = app.commit_action(App.resolve_attack)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/journal/review":
        entry_id = str(body.get("id") or "").strip()
        if not entry_id:
            return 400, {"error": "an entry is required"}
        ok, err = app.commit_action(App.review_journal, entry_id)
        return (200, app.state_payload()) if ok else refused(err)
    if path == "/api/upgrade":
        die = body.get("die")
        face = body.get("face")
        attribute = str(body.get("attribute") or "").strip()
        if die is None or face is None or not attribute:
            return 400, {"error": "die, face, and attribute are required"}
        try:
            state = app.commit_action(
                App._logged_engine_result, Engine.spend_face_point, die, int(face), attribute)
        except EngineError as err:
            return refused(str(err))
        return 200, state
    if path == "/api/gm/act":
        if not gm:
            return 403, {"error": "the GM screen is for the host"}
        app.gm_desk()
        try:
            result = app.commit_action(App.gm_act, body)
        except (EngineError, ValueError, TypeError) as err:
            return 400, {"error": str(err)}
        return 200, {"ok": True, "result": result, "message": result.get("message", "")}
    if path == "/api/act":
        ok, err, payload = app.commit_action(
            App.run_act, body, player_only=not gm)
        return (200, payload) if ok else refused(err, payload)
    if path == "/api/turn":
        text = str(body.get("text") or "").strip()
        if not text:
            return 400, {"error": "say what you do"}
        narrating = gm and body.get("as") == "gm"
        action = App.player_message if app.session.manual and not narrating else _answered_turn
        try:
            return 200, app.commit_action(action, text)
        except ModelSilent as exc:
            return 502, {"error": str(exc), "state": app.state_payload()}
    return 400, {
        "error": "This table is on the native host. That catalog action is not on this host yet.",
        "state": app.state_payload() if seat or gm else {},
    }


def worker_provider(manual: bool) -> Provider:
    """The model the environment names. A chosen one is kept while its server is
    down, so the table says so. Only ``auto`` falls back to a person."""
    if manual:
        return ScriptedProvider()
    name = (os.environ.get("DM_PROVIDER") or "scripted").lower()
    if name in ("ollama", "local"):
        return OllamaProvider()
    if name in ("routed", "split"):
        return RoutedProvider(
            OllamaProvider(model=os.environ.get("DM_DECIDER_MODEL")
                           or "hf.co/LiquidAI/LFM2.5-230M-GGUF:Q4_K_M"),
            OllamaProvider(model=os.environ.get("DM_NARRATOR_MODEL") or None),
        )
    return build_provider(name)


def catalog_worker_main(args) -> int:
    """JSON lines on stdin. Python builtins apply catalogue play. No HTTP."""
    if args.db != ":memory:":
        os.makedirs(os.path.dirname(os.path.abspath(args.db)) or ".", exist_ok=True)
    try:
        # The host leaves out --manual when a model runs the table. The model's
        # settings are in the environment. With none running, a person does.
        provider = worker_provider(args.manual)
        app = build_app(
            args.scenario, db=args.db, campaign_id=args.campaign,
            provider=provider, seed=args.seed, reset=args.reset,
            token="catalog-worker", manual=isinstance(provider, ScriptedProvider),
            validate=True, force=args.force, play_source=args.play_source,
            deterministic=not args.non_deterministic,
        )
    except (OSError, ValueError) as exc:
        print(exc, file=sys.stderr)
        return 1
    try:
        print("enedi-catalog-worker ready", flush=True)
    except BrokenPipeError:
        app.store.close()
        return 0
    try:
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                request = json.loads(line)
            except json.JSONDecodeError:
                try:
                    print(json.dumps({"status": 400, "body": {"error": "bad worker request"}}), flush=True)
                except BrokenPipeError:
                    return 0
                continue
            if request.get("op") == "shutdown":
                break
            with app.lock:
                status, body = catalog_dispatch(app, request)
            try:
                print(json.dumps({"status": status, "body": body}, ensure_ascii=False, default=str), flush=True)
            except BrokenPipeError:
                return 0
    except BrokenPipeError:
        return 0
    finally:
        app.store.close()
    return 0


def native_host_bin() -> str | None:
    """The native table host, when this checkout or install has built it."""
    named = os.environ.get("ENEDI_HOST") or ""
    if named and os.path.isfile(named):
        return named
    here = os.path.dirname(os.path.abspath(__file__))
    roots = [
        os.path.join(here, "..", "..", "core", "target", "debug", "enedi_host"),
        os.path.join(here, "..", "..", "core", "target", "release", "enedi_host"),
        os.path.join(here, "..", "enedi_host"),
    ]
    for path in roots:
        if os.path.isfile(path):
            return os.path.abspath(path)
    return None


def table_ai_env(provider: str, *, model: str | None = None,
                 decider: str | None = None, manual: bool = False) -> dict[str, str]:
    """The chosen GM, in the settings the native host and its worker read."""
    if manual:
        return {"DM_TABLE_MANUAL": "1"}
    env = {"DM_PROVIDER": provider, "DM_TABLE_MANUAL": ""}
    if model:
        env["DM_OPENAI_MODEL" if provider == "openai" else "DM_MODEL"] = model
        if provider == "routed":
            env["DM_NARRATOR_MODEL"] = model
    if decider:
        env["DM_DECIDER_MODEL"] = decider
    return env


def native_host_command(*flags: str, scenario: str, seed: int | None = None,
                        ai: dict[str, str] | None = None) -> tuple[list[str], dict[str, str]]:
    """The native host's arguments and environment for one scenario."""
    binary = native_host_bin()
    if not binary:
        raise FileNotFoundError("enedi_host")
    engine = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
    env = os.environ.copy()
    env.update(ai or {})
    env.setdefault("DM_PYTHON", sys.executable)
    env.setdefault("DM_ENGINE_DIR", engine)
    env.setdefault("DM_CONTENT", engine)
    if seed is not None:
        env["ENEDI_CATALOG_SEED"] = str(seed)
    return [binary, *flags, "--scenario", os.path.abspath(scenario)], env


def start_native_live(
    *flags: str,
    scenario: str,
    db: str,
    campaign: str,
    host: str,
    port: int,
    seed: int | None,
    token: str | None,
    ai: dict[str, str] | None = None,
) -> int | None:
    """Serve the live table from enedi_host. Python stays the catalogue worker."""
    import signal
    import subprocess

    try:
        args, env = native_host_command(*flags, "--print-links", scenario=scenario,
                                        seed=seed, ai=ai)
    except FileNotFoundError:
        return None
    if host == "localhost":
        host = "127.0.0.1"
    os.makedirs(os.path.dirname(os.path.abspath(db)), exist_ok=True)
    args += ["--db", db, "--campaign", campaign, "--bind", f"{host}:{port}"]
    env["ENEDI_HOST_TOKEN"] = token or secrets.token_urlsafe(24)
    env["ENEDI_GUEST_TOKEN"] = secrets.token_urlsafe(24)
    if not env.get("DM_STUDIO_WEB"):
        web = os.path.join(env["DM_ENGINE_DIR"], "..", "studio", "target", "web")
        if os.path.isfile(os.path.join(web, "app_bg.wasm")):
            env["DM_STUDIO_WEB"] = os.path.abspath(web)
    child = subprocess.Popen(args, env=env)
    if threading.current_thread() is threading.main_thread():
        # A stopped launcher takes its host with it. Otherwise the host would
        # keep the port and the saved table.
        signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    try:
        return child.wait()
    except KeyboardInterrupt:
        return 0
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(
        prog="dmcore.serve",
        description="Solo phone + PC host: the PC runs the engine and AI GM, "
                    "the phone plays over the LAN.")
    p.add_argument("--scenario", default="scenarios/nightmare_dicebound.yaml")
    p.add_argument("--db", default=os.path.join("data", "phone.sqlite"))
    p.add_argument("--campaign", default="solo", help="campaign id (resumed if it exists)")
    p.add_argument("--host", default="0.0.0.0", help="bind address (127.0.0.1 = this PC only)")
    p.add_argument("--port", type=int, default=8000)
    p.add_argument("--provider", choices=["auto", "ollama", "openai", "scripted", "routed"],
                   default=os.environ.get("DM_PROVIDER") or "auto")
    p.add_argument("--model", help="override the model name (the narrator, in routed mode)")
    p.add_argument("--decider",
                   help="model for the structured decision, in --provider routed "
                        "(default: a small JSON model such as LFM2.5-230M)")
    p.add_argument("--seed", type=int, default=None, help="seed dice for reproducible play")
    p.add_argument("--play-source", default="human",
                   choices=["human", "cursor", "scripted", "unknown"],
                   help="provenance tag for Stats playthroughs")
    p.add_argument("--non-deterministic", action="store_true",
                   help="live dice (no seed); Stats Replay disabled")
    p.add_argument("--reset", action="store_true", help="start a fresh campaign")
    p.add_argument("--manual", action="store_true", help="human GM mode on a private host")
    p.add_argument("--role-scoped", action="store_true", help="separate host and guest credentials")
    p.add_argument("--token", default=os.environ.get("DM_TABLE_TOKEN") or None,
                   help="fixed access token (default: DM_TABLE_TOKEN, else random each start)")
    p.add_argument("--public-url",
                   help="public base URL for WWW join/QR links "
                        "(e.g. https://table.example.com)")
    p.add_argument("--force", action="store_true", help="run despite scenario warnings")
    p.add_argument(
        "--catalog-worker",
        action="store_true",
        help="apply catalogue builtins for the native host; do not serve HTTP",
    )
    p.add_argument(
        "--catalog-check",
        action="store_true",
        help="print what the catalogue builtins find wrong with the scenario",
    )
    args = p.parse_args(argv)
    if args.catalog_check:
        print(json.dumps(load_scenario(args.scenario).builtin_issues()))
        return 0
    if args.catalog_worker:
        return catalog_worker_main(args)
    flags = ["--play-source", args.play_source]
    flags += [name for name, on in (("--reset", args.reset), ("--force", args.force),
                                    ("--non-deterministic", args.non_deterministic)) if on]
    if args.public_url:
        flags += ["--public-url", args.public_url]
    native = start_native_live(
        *flags,
        scenario=args.scenario,
        db=args.db,
        campaign=args.campaign,
        host=args.host,
        port=args.port,
        seed=args.seed,
        token=args.token,
        ai=table_ai_env(args.provider, model=args.model, decider=args.decider,
                        manual=args.manual),
    )
    if native is not None:
        return native
    print("build enedi_host before starting a live table", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
