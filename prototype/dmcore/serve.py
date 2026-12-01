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
import re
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

from . import environment
from .author import check_document, read_document, save_document
from .dice import Roller, attribute_points, validate_character_dice
from .engine import (Engine, EngineError, affordability_gaps, validate_vitals,
                     VITALS_PER_LEVEL, vitals_budget)
from .provider import Provider, build_provider
from .scenario import load_scenario
from .session import Session, execute_action
from .state import StateStore
from .systems import delete_profile, profile_for, rulesets_payload, save_profile
from .voice import MAX_AUDIO_BYTES, get_transcriber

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
    if kind == "equip":
        replaced = f" (stowed {r.get('replaced')})" if r.get("replaced") else ""
        return f"Readied {r.get('item')}{replaced}. It becomes active next round."
    if kind == "unequip":
        return f"Stowed {r.get('item')}."
    if kind == "strike":
        return (f"Bare fist: d20 {r.get('d20')} vs AC {r.get('ac')} → "
                f"{'hit' if r.get('hit') else 'miss'}"
                + (f", {r.get('damage')} damage" if r.get("damage") else "") + ".")
    if kind == "improvise":
        label = r.get("item_name") or r.get("item")
        text = f"{label}.{r.get('ability')}: {r.get('result')}"
        effect = r.get("effect") or {}
        if effect:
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
                 token: str, base_campaign: str, seed: int | None = None,
                 transcriber=None) -> None:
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
        self.last_check: dict | None = None
        self.last_attack: dict | None = None
        self.last_turn_ms: int | None = None
        # The most recent item the player gained or lost this turn, surfaced as a
        # callout on the phone ("You found the Brass Key" / "You gave it to Knott").
        self.last_callout: dict | None = None
        self.transcriber = transcriber or get_transcriber()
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
        profile = profile_for(c.ruleset)
        light_tier = self.engine._actor_light_tier(pc)
        in_combat = self.engine.in_combat(pc.id) if c.ruleset == "dicebound" else False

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
            hand.append({
                "id": card.get("id"),
                "name": card.get("name"),
                "kind": card.get("kind"),
                "abilities": _ability_rows(card.get("abilities")),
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
            # The modular UI contract: capabilities and labels, not ruleset names.
            "system": profile,
            "provider": self.provider.name,
            "location": ({
                "id": loc.id, "name": loc.name, "description": loc.description,
                "modifies": dict(loc.modifies or {}),
                "environment": loc.environment or "",
                "effective_environment": environment.effective_status(
                    loc.environment or "", light_tier),
                "light": light_tier,
            } if loc else None),
            "pc": {
                "id": pc.id, "name": pc.name, "hp": pc.hp, "max_hp": pc.max_hp,
                "ac": pc.ac, "sanity": pc.data.get("sanity"),
                "max_sanity": pc.data.get("max_sanity"),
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
                "sheet": profile["sheet"],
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
                # Dicebound only; the profile's `hands` capability gates the UI.
                "hands": hands,
                "in_combat": in_combat,
                "round": token,
            },
            "intro": self.scenario.setup or "",
            "scene": {
                "captain": self.engine.captain_state(pc.id),
                "threat": threat,
                "revealed": sorted(revealed),
                "sight": scene.get("sight") or ("all" if revealed else "none"),
            },
            "places": places,
            "ground": ground,
            "improvised": improvised,
            "hand": hand,
            "enemies": enemies,
            "objectives": objectives,
            "facts": facts,
            "transcript": self.transcript[-40:],
            "last_gate": self.last_gate,
            "last_check": self.last_check,
            "last_shown": self.last_shown,
            "last_attack": self.last_attack,
            "callout": self.last_callout,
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
            if kind == "take":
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

    def _split_dialogue(self, narration: str) -> tuple[str, list]:
        """Pull NPC speech out of the GM's narration into {who, text} bubbles.

        A dialogue segment reads ``Name: "speech"`` and names an NPC present in the
        scene; the rest stays prose. A line the *player* is quoted is kept as prose
        (the echo the prompt forbids), never turned into a bubble. A segment is split
        whether it owns its line or trails prose on the same line.
        """
        text = narration or ""
        c = self.engine.campaign
        pc = self._pc()
        pc_key = pc.name.strip().lower()
        # Canonical NPC names, with the surname as a loose match key.
        roster = []
        for n in self.scenario.npcs.values():
            nm = n.name.strip()
            key = nm.lower()
            roster.append((key, key.split()[-1], nm))
        full_re = re.compile(
            r'^\s*([A-Z][\w.\'\-]+(?:\s+[A-Z][\w.\'\-]+){0,3})\s*:\s*["“](.+?)["”]\s*$')
        inline_re = re.compile(
            r'(?<=\.)\s*([A-Z][\w.\'\-]+(?:\s+[A-Z][\w.\'\-]+){0,3})\s*:\s*["“](.+?)["”]\s*$')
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
                    if lead:
                        prose_lines.append(lead)
                    bubbles.append({"who": disp, "text": quote})
                    continue
            prose_lines.append(raw)
        prose = "\n".join(prose_lines).strip()
        return prose, bubbles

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

    def equip(self, item: str, replace: str | None = None) -> tuple[bool, str | None]:
        """Ready an item into a hand (D-019). It is active next round."""
        try:
            r = execute_action({"type": "equip", "actor": "pc", "item": item,
                                "replace": replace}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def unequip(self, item: str) -> tuple[bool, str | None]:
        """Stow a hand item back into the pack."""
        try:
            r = execute_action({"type": "unequip", "actor": "pc", "item": item},
                               self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def strike(self, target: str, attribute: str | None = None) -> tuple[bool, str | None]:
        """A bare-fisted attack — the fallback when no weapon is in hand."""
        try:
            r = execute_action({"type": "strike", "actor": "pc", "target": target,
                                "attribute": attribute or None}, self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        self.transcript.append({"role": "system", "text": describe_result(r), "meta": r})
        return True, None

    def improvise(self, item: str, ability: str | None = None,
                  target: str | None = None) -> tuple[bool, str | None]:
        """Grab a room object and use it in the same round (D-019)."""
        try:
            r = execute_action({"type": "improvise", "actor": "pc", "item": item,
                                "ability": ability or None, "target": target or None},
                               self.engine)
        except EngineError as e:
            self.transcript.append({
                "role": "system", "text": f"Rejected — {e}",
                "meta": {"kind": "rejection", "reason": str(e)},
            })
            return False, str(e)
        if r.get("gate"):
            self.last_gate = r["gate"]
        world = self.engine._world_item(item)
        if world is not None:
            r["item_name"] = world.name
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
        self.last_callout = self._callout_from_results([r]) or self.last_callout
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
            "role": "npc", "who": r.get("who") or "the captain", "text": r.get("text") or "", "meta": r,
        })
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
            issues = validate_character_dice(dice)
            if issues:
                return "; ".join(issues)
        return None

    def _set_vitals(self, hp, sanity) -> tuple[bool, str | None]:
        if hp is None or sanity is None:
            return True, None
        try:
            execute_action({"type": "set_vitals", "actor": "pc", "hp": hp,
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
            r = execute_action({"type": "set_dice", "actor": "pc", "dice": dice}, self.engine)
        except EngineError as e:
            return False, str(e)
        self.transcript.append({
            "role": "system",
            "text": "Dice forged. The faces are the stats.",
            "meta": r,
        })
        return True, None

    def keep_dice(self, hp=None, sanity=None) -> tuple[bool, str | None]:
        err = self._creation_error(hp, sanity)
        if err:
            return False, err
        ok, err = self._set_vitals(hp, sanity)
        if not ok:
            return False, err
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
            # Split NPC speech out of the narration into its own bubble(s), so an NPC
            # line shows with a name + avatar instead of being folded into the scene.
            prose, bubbles = self._split_dialogue(tr.narration)
            self.transcript.append({"role": "gm", "text": prose, "bubbles": bubbles})
        elif tr.results or tr.rejections:
            # The model produced no words this round, but the engine resolved the
            # player's action — that is a thin narration, not a broken GM.
            self.transcript.append({
                "role": "system",
                "text": "Your action went through; the GM's voice is caught in the fog this round.",
            })
        else:
            self.transcript.append({
                "role": "system",
                "text": "The GM did not answer. Is Ollama still running on the PC?",
            })
        for r in tr.results:
            r = self._enrich(r)
            if r.get("gate"):
                self.last_gate = r["gate"]
            if r.get("kind") == "check" and r.get("result"):
                self.last_check = r["result"]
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
        # Surface the most recent item the player gained or lost this turn as a
        # callout on the phone; it persists until the next movement.
        moved = self._callout_from_results(tr.results)
        if moved:
            self.last_callout = moved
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
        self.last_check = None
        self.last_attack = None
        self.last_turn_ms = None
        self.last_callout = None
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
            entry.update({
                "id": scenario.id,
                "title": scenario.title,
                "ruleset": scenario.ruleset,
                "description": scenario.description or "",
            })
            scenarios.append(entry)
        return {
            "ok": True,
            "running_file": running.name if running else "",
            "running_title": self.scenario.title,
            "token": self.token,
            "bases": _join_bases(host),
            "scenarios": scenarios,
        }

    def launch(self, filename: str) -> tuple[bool, str | None]:
        """Replace the campaign on the table with a fresh game of ``filename``.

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
        hard = [issue for issue in scenario.validate() if not str(issue).startswith("warning:")]
        if hard:
            return False, "; ".join(hard)
        campaign_id = (
            f"{self.base_campaign}-{time.strftime('%Y%m%d-%H%M%S')}-{secrets.token_hex(2)}"
        )
        campaign = scenario.build_campaign(campaign_id, seed=self.seed)
        self.store.create_campaign(campaign)
        engine = Engine(campaign, store=self.store, roller=Roller(seed=self.seed))
        self.scenario = scenario
        self.scenario_path = str(path)
        self.engine = engine
        self.session = Session(scenario, engine, provider=self.provider, manual=False)
        self.transcript = [{
            "role": "system",
            "text": f"Launched {scenario.title}. Campaign {campaign_id}.",
        }]
        self.last_gate = None
        self.last_shown = None
        self.last_check = None
        self.last_attack = None
        self.last_turn_ms = None
        self.last_callout = None
        self._persist_transcript()
        return True, None


def _scenarios_dir() -> Path:
    return (Path(__file__).resolve().parent.parent / "scenarios").resolve()


def _join_bases(host_header: str) -> list[str]:
    """Origins a phone on this LAN can open. The token is added by the library page."""
    host = (host_header or "127.0.0.1").split(",")[0].strip()
    port = "8000"
    if host.startswith("["):
        # [::1]:8000
        if "]" in host and host.endswith("]") is False and ":" in host.split("]", 1)[-1]:
            port = host.rsplit(":", 1)[-1]
    elif ":" in host:
        port = host.rsplit(":", 1)[-1]
    if not port.isdigit():
        port = "8000"
    bases = [f"http://127.0.0.1:{port}"]
    for ip in lan_ips():
        url = f"http://{ip}:{port}"
        if url not in bases:
            bases.append(url)
    return bases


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
                "/app": app._load_page("app.html"),
                "/rules": app._load_page("rules.html"),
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
            if parsed.path == "/api/library":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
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
            if parsed.path == "/api/state":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                with app.lock:
                    self._json(200, app.state_payload())
                return
            if parsed.path == "/api/voice":
                if not self._token_ok():
                    self._json(403, {"error": "unauthorized"})
                    return
                self._json(200, app.transcriber.status())
                return
            self._json(404, {"error": "not found"})

        def do_POST(self) -> None:  # noqa: N802
            if not self._token_ok():
                self._json(403, {"error": "unauthorized"})
                return
            path = urlparse(self.path).path
            # Voice is the one upload route: raw audio, no JSON, and deliberately
            # outside the engine lock — Hex may take a few seconds and must never
            # stall a fast action at the table.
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
                    if path == "/api/equip":
                        item = str(body.get("item") or "").strip()
                        if not item:
                            self._json(400, {"error": "an item is required"})
                            return
                        replace = str(body.get("replace") or "").strip() or None
                        ok, err = app.equip(item, replace)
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
                        ok, err = app.unequip(item)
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
                        ok, err = app.strike(target, attribute)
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
                        ok, err = app.improvise(item, ability, target)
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
                        hp = body.get("hp")
                        sanity = body.get("sanity")
                        if body.get("skip"):
                            ok, err = app.keep_dice(hp, sanity)
                        else:
                            dice = body.get("dice")
                            if not isinstance(dice, list):
                                self._json(400, {"error": "dice are required"})
                                return
                            ok, err = app.forge_dice(dice, hp, sanity)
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
                    if path == "/api/launch":
                        ok, err = app.launch(str(body.get("file") or ""))
                        if not ok:
                            self._json(400, {"error": err})
                        else:
                            self._json(200, app.library_payload(self.headers.get("Host", "")))
                        return
                    if path == "/api/ruleset/delete":
                        try:
                            delete_profile(str(body.get("id") or ""))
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
              reset: bool = False, token: str | None = None,
              transcriber=None) -> App:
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
              base_campaign, seed, transcriber=transcriber)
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
    print(f"  http://127.0.0.1:{port}/app?k={token}     (library — start here)")
    print(f"  http://127.0.0.1:{port}/?k={token}        (player console, this PC)")
    print(f"  http://127.0.0.1:{port}/gm?k={token}      (GM master screen, this PC)")
    print(f"  http://127.0.0.1:{port}/edit?k={token}    (scenario editor, this PC)")
    print(f"  http://127.0.0.1:{port}/rules?k={token}   (rules editor, this PC)")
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
