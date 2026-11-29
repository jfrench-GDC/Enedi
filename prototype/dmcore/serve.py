"""Solo phone + PC server (milestone M1).

The PC is the host: it runs the scenario, the authoritative engine, the SQLite
state, and the AI GM (local Ollama). The phone is a thin browser client on the
same Wi-Fi. **The engine boundary is unchanged** — the phone sends *proposed*
actions, the server routes them through the same ``Session``/``execute_action``
interpreter the CLI uses, and only the engine commits state.

    python3 -m dmcore.serve --scenario scenarios/nightmare_dicebound.yaml

The server prints a tokenised URL (``?k=...``). Open it on the phone; the token
is exchanged for an HttpOnly cookie. This is LAN-grade access control, not
internet-grade: bind to ``127.0.0.1`` if you do not want other devices to reach it.

Why stdlib: the prototype's whole point is a thin, dependency-light core. The
server is threaded so a fast, local action (roll · play · react · resolve) is not
blocked behind a slow AI-GM turn: each request runs in its own thread, and a
single re-entrant engine lock serialises *state mutations* so the engine graph is
never half-written by two actions at once. The lock is the only shared lock in the
program, and it is held only for the duration of an engine call — not, yet, for the
~35-second model call inside a turn (that split — snapshot, release, model,
re-acquire, apply — is the next latency win; see open-questions O-020).

NOTE: this supersedes the earlier "single-threaded HTTPServer ⇒ serialised, no
locks" design. That model made every fast action *feel* as slow as a GM turn —
the exact "floaty and disjointed" complaint the phone is meant to avoid.
"""
from __future__ import annotations

import argparse
import json
import os
import secrets
import socket
import sys
import threading
import time
import traceback
from http.cookies import SimpleCookie
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

from .author import check_document, read_document, save_document
from .dice import Roller, attribute_points
from .engine import Engine, EngineError, affordability_gaps
from .provider import Provider, build_provider
from .scenario import load_scenario
from .session import Session, execute_action
from .state import StateStore

WEB_DIR = Path(__file__).resolve().parent / "web"
COOKIE = "dm_token"
ATTRS = ("Brawn", "Finesse", "Vision", "Resolve")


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


def _gate_line(g: dict) -> str:
    parts = [f"d20 {g.get('d20')}"]
    if g.get("proficiency"):
        parts.append(_signed(g.get("proficiency")))
    if g.get("excess"):
        parts.append(f"excess {_signed(g.get('excess'))}")
    return (f"{' '.join(parts)} = {g.get('total')} vs DC "
            f"{g.get('effective_dc')} → {g.get('outcome')}")


def describe_result(r: dict) -> str:
    """One readable system line for an engine result."""
    kind = r.get("kind")
    if kind == "roll_round":
        shown = r.get("shown") or []
        bits = ", ".join(f"{d.get('die')} → {_face_label(d.get('face'))}" for d in shown)
        return f"Rolled {bits}. Pool: {_pool_label(r.get('pool') or {})}."
    if kind == "use_ability":
        label = r.get("item_name") or r.get("item")
        text = f"{label}.{r.get('ability')}: {r.get('result')}"
        effect = r.get("effect") or {}
        if effect:
            text += f" — {_effect_label(effect)}"
        return text + "."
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
        return (f"You {r.get('reaction')}: effective AC {p.get('effective_ac')} "
                f"({'would hit' if p.get('would_hit') else 'dodged'}).")
    if kind == "enemy_attack":
        hit = "hit" if r.get("hit") else "miss"
        dice = r.get("damage_dice") or []
        dice_str = f" (1d4 = {r.get('damage')})" if dice else ""
        return (f"{r.get('attacker_name') or 'An enemy'} strikes: d20 {r.get('d20')} "
                f"vs AC {r.get('ac')} → {hit}{dice_str}.")
    if kind in ("damage", "heal"):
        return f"{r.get('kind')}: now {r.get('new_hp')} hp."
    if kind == "transfer":
        return (f"{r.get('item')}: {r.get('from')} → {r.get('to')}."
                if r.get("ok", True) else f"{r.get('item')}: transfer rejected.")
    if kind == "take":
        return f"Picked up {r.get('name') or r.get('item')}."
    if kind == "depart":
        return "The captain casts off, and the dock falls behind."
    if kind == "remain":
        return "The captain leaves you on the dock."
    if kind == "look":
        return r.get("note") or "You look into the fog."
    if kind == "examine":
        return r.get("note") or "You look closer."
    if kind == "talk":
        return r.get("text") or "The captain speaks."
    if kind == "roll":
        return f"{r.get('formula')} = {r.get('total')}."
    if kind == "move":
        return f"Moved to {r.get('location')}."
    if kind == "objective":
        return f"Objective {r.get('name')}: {r.get('status')}."
    if kind == "condition":
        return "Condition changed."
    if kind == "fact":
        return "A fact was recorded."
    return json.dumps(r, ensure_ascii=False)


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
class App:
    def __init__(self, scenario, engine: Engine, store: StateStore, provider: Provider,
                 token: str, base_campaign: str, seed: int | None = None) -> None:
        self.scenario = scenario
        self.engine = engine
        self.store = store
        self.provider = provider
        self.token = token
        self.base_campaign = base_campaign
        self.seed = seed
        self.session = Session(scenario, engine, provider=provider, manual=False)
        self.transcript: list[dict] = []
        self.last_gate: dict | None = None
        self.last_shown: list | None = None
        self.last_attack: dict | None = None
        self.last_turn_ms: int | None = None
        self.index_html = self._load_index()
        self.gm_html = self._load_gm()
        # One re-entrant lock over all engine mutations/reads, so a threaded request
        # can never see or write a half-applied campaign. See module docstring.
        self.lock = threading.RLock()
        loc = self._location_name()
        self.transcript.append({
            "role": "system",
            "text": f"Campaign {engine.campaign.id} at {loc}. "
                    f"GM: {provider.name}.",
        })
        self._resume_transcript()

    def _transcript_path(self) -> Path | None:
        path = getattr(self.store, "path", None)
        if not path or path == ":memory:":
            return None
        return Path(path).with_name("live-transcript.json")

    def _resume_transcript(self) -> None:
        """The phone's narration lives in memory. Keep it across a restart."""
        path = self._transcript_path()
        if path is None or not path.exists():
            return
        try:
            saved = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return
        lines = saved.get("transcript") if isinstance(saved, dict) else None
        if saved.get("campaign_id") == self.engine.campaign.id and isinstance(lines, list) and lines:
            self.transcript = lines
            if isinstance(saved.get("last_shown"), list):
                self.last_shown = saved["last_shown"]
            if isinstance(saved.get("last_gate"), dict):
                self.last_gate = saved["last_gate"]

    def _persist_transcript(self) -> None:
        path = self._transcript_path()
        if path is None:
            return
        try:
            path.write_text(json.dumps({
                "campaign_id": self.engine.campaign.id,
                "transcript": self.transcript[-80:],
                "last_shown": self.last_shown,
                "last_gate": self.last_gate,
            }, ensure_ascii=False), encoding="utf-8")
        except OSError:
            pass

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
    def _load_gm() -> str:
        path = WEB_DIR / "gm.html"
        try:
            return path.read_text(encoding="utf-8")
        except OSError:
            return ("<!doctype html><meta name=viewport content='width=device-width'>"
                    "<h1>dmcore/web/gm.html is missing</h1>")

    # -- payloads --
    def _pc(self):
        pc = self.engine.campaign.entity("pc")
        if pc is None:
            raise RuntimeError("this scenario has no entity with id 'pc'")
        return pc

    def _location_name(self) -> str:
        c = self.engine.campaign
        loc = self.scenario.location(c.current_location) if c.current_location else None
        return loc.name if loc else (c.current_location or "somewhere")

    def state_payload(self) -> dict:
        c = self.engine.campaign
        pc = self._pc()
        loc = self.scenario.location(c.current_location) if c.current_location else None
        pool = pc.data.get("pool") or {}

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
            abilities = []
            for ab in card.get("abilities") or []:
                if not isinstance(ab, dict):
                    continue
                cost = {str(k): int(v) for k, v in (ab.get("cost") or {}).items()}
                gaps = affordability_gaps(pool, cost)
                abilities.append({
                    "name": ab.get("name") or ab.get("id"),
                    "cost": cost,
                    "check": _check_info(ab.get("check")),
                    "affordable": not gaps,
                    "gaps": gaps,
                    "needs_target": _needs_target(ab),
                    # Effect tiers, with a human blurb each, so the phone's
                    # *preview* can show what a play does before it commits.
                    "effect_blurb": _effect_label(ab.get("effect") or {}),
                    "partial_blurb": _effect_label(ab.get("partial_effect") or {})
                        if ab.get("partial_effect") else "",
                    "fail_blurb": _effect_label(ab.get("fail_effect") or {})
                        if ab.get("fail_effect") else "",
                })
            hand.append({
                "id": card.get("id"),
                "name": card.get("name"),
                "kind": card.get("kind"),
                "abilities": abilities,
            })

        scene = pc.data.get("scene") if isinstance(pc.data.get("scene"), dict) else {}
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
                else:
                    open_item = True
            if tucked:
                places.append({
                    "id": fid,
                    "name": f.get("name") or fid,
                    "text": f.get("text") or "",
                    "closer": fid not in examined,
                })
            elif not open_item and fid not in examined:
                places.append({
                    "id": fid,
                    "name": f.get("name") or fid,
                    "text": f.get("text") or "",
                    "closer": False,
                })
        ground = []
        # Only what a Vision check, or a closer look at one place, has revealed.
        for e in c.entities.values():
            if e.kind != "object" or e.id in held or e.id not in revealed:
                continue
            if e.data.get("at") != c.current_location:
                continue
            ground.append({
                "id": e.id,
                "name": e.name,
                "kind": e.data.get("kind"),
                "found": e.data.get("found") or "",
            })

        threat = bool(scene.get("threat"))
        enemies = []
        if threat:
            enemies = [
                {"id": e.id, "name": e.name, "hp": e.hp, "max_hp": e.max_hp,
                 "ac": e.ac, "to_hit": e.data.get("to_hit", 0),
                 "damage": e.data.get("damage"),
                 "resist": e.data.get("resist") or {},
                 "vuln": e.data.get("vuln") or {},
                 "conditions": e.conditions}
                for e in c.entities.values()
                if e.kind == "enemy" and e.alive()
            ]

        facts = []
        for f in c.facts:
            if f.kind == "gm_secret":
                continue
            if f.known_by and pc.id not in f.known_by:
                continue
            facts.append({"kind": f.kind, "text": f.text})

        noticed = bool(revealed)
        objectives = []
        for name, meta in c.objectives.items():
            when = meta.get("when", "start")
            if when == "noticed" and not noticed:
                continue
            objectives.append({
                "name": name, "status": meta.get("status", "open"),
                "description": meta.get("description", ""),
            })

        payload = {
            "ok": True,
            "campaign_id": c.id,
            "scenario": self.scenario.title,
            "scenario_id": self.scenario.id,
            "ruleset": self.scenario.ruleset,
            "provider": self.provider.name,
            "location": ({
                "id": loc.id, "name": loc.name, "description": loc.description,
                "modifies": dict(loc.modifies or {}),
            } if loc else None),
            "pc": {
                "id": pc.id, "name": pc.name, "hp": pc.hp, "max_hp": pc.max_hp,
                "ac": pc.ac, "sanity": pc.data.get("sanity"),
                "pool": {a: int(pool.get(a, 0)) for a in ATTRS},
                "stats": attribute_points(pc.data.get("dice") or []),
                "proficiency": pc.data.get("proficiency") or {},
                "dice_chosen": bool(pc.data.get("dice_chosen")),
                "conditions": pc.conditions,
                "dice": pc.data.get("dice") or [],
                # The defence reactions offered while an enemy attack is pending,
                # and the attack itself (None when the player is not being struck).
                "reactions": [dict(r) for r in (pc.data.get("reactions") or [])],
                "pending_attack": pc.data.get("pending_attack"),
            },
            "intro": self.scenario.setup or "",
            "scene": {
                "captain": scene.get("captain", "here"),
                "threat": threat,
                "revealed": sorted(revealed),
                "sight": scene.get("sight") or ("all" if revealed else "none"),
            },
            "places": places,
            "ground": ground,
            "hand": hand,
            "enemies": enemies,
            "objectives": objectives,
            "facts": facts,
            "transcript": self.transcript[-40:],
            "last_gate": self.last_gate,
            "last_shown": self.last_shown,
            "last_attack": self.last_attack,
            "last_turn_ms": self.last_turn_ms,
        }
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

    def roll_round(self) -> dict:
        r = execute_action({"type": "roll_round", "actor": "pc"}, self.engine)
        self.last_shown = r.get("shown") or []
        self.last_gate = None
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return self.state_payload()

    def use_ability(self, item: str, ability: str, target: str | None,
                    spend: dict | None = None) -> tuple[bool, str | None]:
        try:
            spec = {"type": "use_ability", "actor": "pc", "item": item,
                    "ability": ability, "target": target or None}
            if spend:
                spec["spend"] = spend
            r = execute_action(spec, self.engine)
            r = self._enrich(r)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if r.get("gate"):
            self.last_gate = r["gate"]
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def take(self, item: str) -> tuple[bool, str | None]:
        try:
            r = execute_action({"type": "take", "actor": "pc", "item": item}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def look(self) -> tuple[bool, str | None]:
        try:
            r = execute_action({"type": "look", "actor": "pc"}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if r.get("gate"):
            self.last_gate = r["gate"]
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def examine(self, feature: str) -> tuple[bool, str | None]:
        try:
            r = execute_action(
                {"type": "examine", "actor": "pc", "feature": feature}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def talk(self, topic: str) -> tuple[bool, str | None]:
        try:
            r = execute_action({"type": "talk", "actor": "pc", "topic": topic}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if r.get("gate"):
            self.last_gate = r["gate"]
        self.transcript.append({
            "role": "npc", "who": "The Captain", "text": r.get("text") or "", "meta": r,
        })
        return True, None

    def forge_dice(self, dice: list) -> tuple[bool, str | None]:
        try:
            r = execute_action({"type": "set_dice", "actor": "pc", "dice": dice}, self.engine)
        except EngineError as e:
            return False, str(e)
        self.transcript.append({
            "role": "system",
            "text": "Dice forged. The faces are the stats.",
            "meta": r,
        })
        return True, None

    def keep_dice(self) -> tuple[bool, str | None]:
        try:
            r = execute_action({"type": "accept_dice", "actor": "pc"}, self.engine)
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
            r = execute_action({"type": "react", "actor": "pc", "reaction": reaction_id},
                               self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def resolve_attack(self) -> tuple[bool, str | None]:
        """Commit the pending enemy attack: hit/miss, then the damage die."""
        try:
            r = execute_action({"type": "resolve", "actor": "pc"}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.last_attack = r
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def turn(self, text: str) -> dict:
        start = time.perf_counter()
        tr = self.session.turn(text)
        self.last_turn_ms = int((time.perf_counter() - start) * 1000)
        self.transcript.append({"role": "player", "text": text})
        if tr.narration:
            self.transcript.append({"role": "gm", "text": tr.narration})
        else:
            self.transcript.append({
                "role": "system",
                "text": "The GM did not answer. Is Ollama still running on the PC?",
            })
        for r in tr.results:
            r = self._enrich(r)
            if r.get("gate"):
                self.last_gate = r["gate"]
            if r.get("kind") == "roll_round":
                self.last_shown = r.get("shown")
            self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        for rej in tr.rejections:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {rej['reason']}",
                "meta": {"kind": "rejection", "reason": rej["reason"]},
            })
        # Keep memory bounded; the engine's logs remain the durable record.
        if len(self.transcript) > 200:
            self.transcript = self.transcript[-200:]
        return self.state_payload()

    def reset(self) -> dict:
        cid = f"{self.base_campaign}-{time.strftime('%Y%m%d-%H%M%S')}-{secrets.token_hex(2)}"
        campaign = self.scenario.build_campaign(cid, seed=self.seed)
        self.store.create_campaign(campaign)
        self.engine = Engine(campaign, store=self.store, roller=Roller(seed=self.seed))
        self.session = Session(self.scenario, self.engine, provider=self.provider, manual=False)
        self.transcript = [{
            "role": "system",
            "text": f"A new game begins at {self._location_name()}.",
        }]
        self.last_gate = None
        self.last_shown = None
        self.last_attack = None
        self.last_turn_ms = None
        return self.state_payload()


# --------------------------------------------------------------------------- #
# HTTP
# --------------------------------------------------------------------------- #
def make_server(app: App, host: str = "127.0.0.1", port: int = 8000) -> ThreadingHTTPServer:
    class Handler(BaseHTTPRequestHandler):
        server_version = "DungeonMaster/0.1"

        # -- plumbing --
        def _token_ok(self) -> bool:
            cookie = SimpleCookie()
            cookie.load(self.headers.get("Cookie", ""))
            morsel = cookie.get(COOKIE)
            return bool(morsel and secrets.compare_digest(str(morsel.value), app.token))

        def _send(self, status: int, body: bytes, ctype: str,
                  extra: dict | None = None) -> None:
            self.send_response(status)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            for k, v in (extra or {}).items():
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)

        def _json(self, status: int, obj: dict) -> None:
            self._send(status, json.dumps(obj, ensure_ascii=False).encode("utf-8"),
                       "application/json; charset=utf-8")

        def _body(self) -> dict:
            try:
                length = int(self.headers.get("Content-Length") or 0)
            except ValueError:
                length = 0
            raw = self.rfile.read(length) if length > 0 else b"{}"
            try:
                return json.loads(raw or b"{}")
            except json.JSONDecodeError:
                return {}

        # -- routes --
        def do_GET(self) -> None:  # noqa: N802
            parsed = urlparse(self.path)
            # Two faces of the same world: the player console (the phone) and the
            # GM master screen (the PC). Both are token-gated; the engine is shared.
            page = {
                "/": app._load_index(),
                "/play": app._load_index(),
                "/console": app._load_index(),
                "/gm": app.gm_html,
                "/edit": app._load_editor(),
            }.get(parsed.path)
            if page is not None:
                supplied = (parse_qs(parsed.query).get("k") or [None])[0]
                if supplied != app.token and not self._token_ok():
                    self._send(403, b"Open the tokenised URL printed by the server "
                                    b"(it contains ?k=...).", "text/plain; charset=utf-8")
                    return
                extra = {}
                if supplied == app.token:
                    extra["Set-Cookie"] = f"{COOKIE}={app.token}; Path=/; HttpOnly; SameSite=Lax"
                self._send(200, page.encode("utf-8"),
                           "text/html; charset=utf-8", extra)
                return
            if parsed.path == "/healthz":
                with app.lock:
                    self._json(200, {"ok": True, "campaign": app.engine.campaign.id})
                return
            if parsed.path == "/api/scenario":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                with app.lock:
                    try:
                        doc = read_document(app.scenario_path)
                    except (OSError, ValueError) as e:
                        self._json(400, {"error": str(e)})
                        return
                    checked = check_document(doc)
                    self._json(200, {"document": doc, **checked})
                return
            if parsed.path == "/api/state":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                with app.lock:
                    self._json(200, app.state_payload())
                return
            self._json(404, {"error": "not found"})

        def do_POST(self) -> None:  # noqa: N802
            if not self._token_ok():
                self._json(403, {"error": "unauthorized"})
                return
            path = urlparse(self.path).path
            body = self._body()
            with app.lock:
                try:
                    if path == "/api/scenario":
                        posted = body.get("document")
                        dry = bool(body.get("dry"))
                        try:
                            if dry:
                                if not isinstance(posted, dict):
                                    self._json(400, {"error": "the editor sent no scenario"})
                                    return
                                from .author import _merge
                                merged = _merge(read_document(app.scenario_path), posted)
                                self._json(200, {"document": merged, **check_document(merged)})
                                return
                            saved = save_document(app.scenario_path, posted)
                        except (OSError, ValueError, RuntimeError) as e:
                            self._json(400, {"error": str(e)})
                            return
                        if not saved.get("ok"):
                            self._json(400, saved)
                            return
                        app.scenario = load_scenario(app.scenario_path)
                        app.session.scenario = app.scenario
                        if app.session.gm is not None:
                            from .gm import system_for
                            app.session.gm.scenario = app.scenario
                            app.session.gm.system = system_for(app.scenario)
                        self._json(200, saved)
                        return
                    if path == "/api/turn":
                        text = str(body.get("text") or "").strip()
                        if not text:
                            self._json(400, {"error": "say what you do"})
                            return
                        if len(text) > 4000:
                            self._json(400, {"error": "that message is too long"})
                            return
                        self._json(200, app.turn(text))
                        return
                    if path == "/api/round":
                        self._json(200, app.roll_round())
                        return
                    if path == "/api/use":
                        item = str(body.get("item") or "").strip()
                        ability = str(body.get("ability") or "").strip()
                        if not item or not ability:
                            self._json(400, {"error": "item and ability are required"})
                            return
                        target = body.get("target") or None
                        spend = body.get("spend") if isinstance(body.get("spend"), dict) else None
                        ok, err = app.use_ability(item, ability, target, spend)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/look":
                        ok, err = app.look()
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
                        ok, err = app.examine(feature)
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
                        ok, err = app.talk(topic)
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
                        ok, err = app.take(item)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/character":
                        if body.get("skip"):
                            ok, err = app.keep_dice()
                        else:
                            dice = body.get("dice")
                            if not isinstance(dice, list):
                                self._json(400, {"error": "dice are required"})
                                return
                            ok, err = app.forge_dice(dice)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/react":
                        reaction = str(body.get("reaction") or "").strip()
                        if not reaction:
                            self._json(400, {"error": "a reaction is required"})
                            return
                        ok, err = app.react(reaction)
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/resolve":
                        ok, err = app.resolve_attack()
                        if not ok:
                            self._json(400, {"error": err, "state": app.state_payload()})
                        else:
                            self._json(200, app.state_payload())
                        return
                    if path == "/api/reset":
                        self._json(200, app.reset())
                        return
                    self._json(404, {"error": "not found"})
                except Exception as e:  # a bug, not a rejected action
                    traceback.print_exc()
                    self._json(500, {"error": f"server error: {e}",
                                     "state": app.state_payload()})

        def log_message(self, fmt: str, *args) -> None:
            # Keep the terminal readable: one line per request, no timestamps.
            sys.stderr.write("  %s\n" % (fmt % args))

    return ThreadingHTTPServer((host, port), Handler)


# --------------------------------------------------------------------------- #
# Entry point
# --------------------------------------------------------------------------- #
def lan_ips() -> list[str]:
    ips = set()
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            s.connect(("8.8.8.8", 80))  # no packets sent; picks the default route
            ips.add(s.getsockname()[0])
        finally:
            s.close()
    except OSError:
        pass
    try:
        for info in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET):
            ip = info[4][0]
            if not ip.startswith("127."):
                ips.add(ip)
    except OSError:
        pass
    return sorted(ips)


def build_app(scenario_path: str, *, db: str = ":memory:", campaign_id: str = "solo",
              provider: Provider | None = None, seed: int | None = None,
              reset: bool = False, token: str | None = None) -> App:
    scenario = load_scenario(scenario_path)
    store = StateStore(db)
    base_campaign = campaign_id
    if reset:
        campaign_id = f"{campaign_id}-{time.strftime('%Y%m%d-%H%M%S')}-{secrets.token_hex(2)}"
    try:
        campaign = store.load_campaign(campaign_id)
    except KeyError:
        campaign = scenario.build_campaign(campaign_id, seed=seed)
        store.create_campaign(campaign)
    engine = Engine(campaign, store=store, roller=Roller(seed=seed))
    prov = provider or build_provider(None)
    app = App(scenario, engine, store, prov, token or secrets.token_urlsafe(6),
              base_campaign, seed)
    app.scenario_path = os.path.abspath(scenario_path)
    return app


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
    p.add_argument("--provider", choices=["auto", "ollama", "openai", "scripted"],
                   default="auto")
    p.add_argument("--model", help="override the model name")
    p.add_argument("--seed", type=int, default=None, help="seed dice for reproducible play")
    p.add_argument("--reset", action="store_true", help="start a fresh campaign")
    p.add_argument("--token", help="fixed access token (default: random each start)")
    p.add_argument("--force", action="store_true", help="run despite scenario warnings")
    args = p.parse_args(argv)

    scenario = load_scenario(args.scenario)
    issues = scenario.validate()
    if issues and not args.force:
        print(f"Scenario {scenario.id!r} has {len(issues)} issue(s):")
        for i in issues:
            print(f"  - {i}")
        print("Fix them, or pass --force to run anyway.")
        return 1
    if issues:
        print(f"[warning] running with {len(issues)} unresolved issue(s)")

    if args.db != ":memory:":
        os.makedirs(os.path.dirname(os.path.abspath(args.db)), exist_ok=True)

    provider = build_provider(args.provider, model=args.model, auto_local=True)
    app = build_app(args.scenario, db=args.db, campaign_id=args.campaign,
                    provider=provider, seed=args.seed, reset=args.reset,
                    token=args.token)
    httpd = make_server(app, args.host, args.port)
    port = httpd.server_address[1]
    token = app.token

    print("\nDungeonMaster — solo phone server")
    print(f"  campaign: {app.engine.campaign.id}")
    print(f"  provider: {provider.name}"
          + (f" ({getattr(provider, 'model', '')})" if getattr(provider, "model", "") else ""))
    if provider.name == "scripted":
        print("  [!] No local model reachable — using the scripted GM. "
              "Start Ollama for the real GM.")
    print("\nOpen on your phone (same Wi-Fi):")
    if args.host in ("0.0.0.0", ""):
        ips = lan_ips()
        if ips:
            for ip in ips:
                print(f"  http://{ip}:{port}/?k={token}        (player console)")
        else:
            print(f"  http://<this-PC's-LAN-IP>:{port}/?k={token}   (player console)")
    print(f"  http://127.0.0.1:{port}/?k={token}        (player console, this PC)")
    print(f"  http://127.0.0.1:{port}/gm?k={token}      (GM master screen, this PC)")
    print(f"  http://127.0.0.1:{port}/edit?k={token}    (scenario editor, this PC)")
    print("\nKeep this terminal open. Ctrl-C stops the server.")
    if args.host == "0.0.0.0":
        print("If the phone cannot connect, allow Python through the macOS firewall "
              "and check both devices are on the same network.")
    print()

    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        print("\nStopping.")
    finally:
        httpd.server_close()
        app.store.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
