"""The session run loop.

A session ties together the engine, the state store, the scenario, and a provider
(human or AI). One thing routes *all* state changes: ``execute_action``. Both the
human-GM mode (typed @-commands) and the AI-GM mode (fenced-JSON actions from the
model) feed the *same* interpreter, so the "engine is the source of truth"
boundary holds identically in both modes — exactly the concept's "two ways to run
a scenario, same authoring."

The slice's input is typed text. That typed text *is* the stand-in for the
commit-button on a phone (decision D-010): "say your action, commit it."
"""
from __future__ import annotations

import re
import sqlite3
from contextlib import contextmanager, nullcontext
from copy import deepcopy
from dataclasses import dataclass, field

from .contract import digest_of
from .core_bridge import ExecutorUnavailable, host_unavailable
from .dice import DiceError, Roll
from .engine import Engine, EngineError, RollParked
from .engines.quorum import MOVES as QUORUM_MOVES
from .gm import GM
from .provider import (KNOWN_ACTION_TYPES, Provider, ProviderResponse, SCRIPTED_HOLDING,
                       build_provider, gate_actions, player_wants_to_glance, player_wants_to_look,
                       player_stays_put, player_wants_to_move, player_wants_to_search,
                       player_wants_to_take, text_names_item)
from .scenario import Scenario
from .state import StateStore, Campaign


@dataclass
class TurnResult:
    player_text: str
    narration: str
    actions: list = field(default_factory=list)
    results: list = field(default_factory=list)  # engine results, incl. rejections
    rejections: list = field(default_factory=list)
    remaining: list = field(default_factory=list)
    injected_look: bool = False
    injected_move: bool = False
    parked: bool = False


# --------------------------------------------------------------------------- #
# The action interpreter — the ONLY way to change state (via the engine)
# --------------------------------------------------------------------------- #
def _voice_line(voice: str | None) -> str:
    """One instruction line for narration register (scenario-authored)."""
    text = (voice or "").strip()
    if text:
        return f"VOICE (authoritative): {text}"
    return (
        "VOICE: Match the scenario's established setting and diction. "
        "Do not default to Victorian gothic, plague fog, or Charles Mayhew unless "
        "this scenario is that story."
    )


def _consequence(results: list, rejections: list, *, voice: str | None = None) -> str:
    """Tell the GM what the engine just resolved, so the NPC can answer it."""
    voice_bit = _voice_line(voice)
    if not results and not rejections:
        return (
            "No engine beat this turn — only conversation and presence. "
            "Narrate briefly in character. NPCs may speak ONLY from their knows lists "
            "in GAME STATE (hard ceiling). If asked beyond that, they hedge or refuse; "
            "they do not invent lore or secrets. Do not emit actions. "
            + voice_bit
        )
    lines = [
        "The engine has resolved the attempt. Narrate only the consequence, "
        "in character. Do not repeat the player's words. "
        "NPC speech stays inside each person's knows list — invent nothing beyond it. "
        + voice_bit,
    ]
    for r in results:
        if r.get("kind") == "check":
            outcome = (r.get("result") or {})
            lines.append(
                f"Check {outcome.get('ability', '')}: total {outcome.get('total')} "
                f"vs DC {outcome.get('dc')} -> "
                f"{'success' if outcome.get('success') else 'failure'}."
            )
        elif r.get("kind") == "look":
            note = str(r.get("note") or "").strip()
            lines.append(
                f"Look result {r.get('result')}. "
                "WHAT WAS FOUND (authoritative — invent nothing): "
                f"<<<\n{note}\n>>> "
                "Second person as you. Do not emit actions."
            )
        elif r.get("kind") == "examine":
            note = str(r.get("note") or "").strip()
            lines.append(
                f"Examine {r.get('feature') or r.get('name') or 'a place'}. "
                "WHAT WAS FOUND (authoritative — invent nothing absent): "
                f"<<<\n{note}\n>>> "
                "Second person as you. Do not paste the note verbatim as a brochure. "
                "Do not emit actions."
            )
        elif r.get("kind") == "read":
            page = str(r.get("text") or r.get("note") or "").strip()
            lines.append(
                f"Read {r.get('name') or r.get('item')}. "
                "THE PAGE is shown separately on screen — do NOT paste or closely rewrite "
                "its body into your narration. Authoritative page (for atmosphere only; "
                "invent nothing absent): "
                f"<<<\n{page}\n>>> "
                "Narrate only a sentence or two of framing for reading — not the page itself. "
                "Second person as you. Do not invent NPC speech. Do not add a secret the page "
                "does not contain. Do not roll. Do not emit actions."
            )
        elif r.get("kind") == "glance":
            note = str(r.get("note") or "").strip()
            lines.append(
                f"Glance. WHAT STANDS IN SIGHT (authoritative — invent nothing): "
                f"<<<\n{note}\n>>> "
                "Do not say the place is empty of what this names. Second person as you. "
                "Do not emit actions."
            )
        elif r.get("kind") == "talk":
            who = r.get("who") or "the NPC"
            if r.get("perform") or not str(r.get("text") or "").strip():
                learned = r.get("learned") or []
                learned_bit = (
                    f" The player newly learned: {', '.join(str(x) for x in learned)}."
                    if learned else ""
                )
                lines.append(
                    f"Talk with {who} (topic {r.get('topic')}).{learned_bit} "
                    f"Perform {who}'s reply as a person answering what was said. "
                    f"Speak ONLY from their HARD CEILING in GAME STATE — invent nothing "
                    f"beyond it; do not dump every fact they know; if asked beyond the "
                    f"ceiling, hedge or refuse. Their reply is ONE line that answers "
                    f"this question, not a recital of their voice sample. If they speak, "
                    f"your narration must not say they stay silent or offer nothing. "
                    f"Do not emit depart or remain unless the "
                    f"player asked to leave with them or sent them away."
                )
            else:
                lines.append(
                    f"Talk {r.get('topic')}. AUTHORITATIVE LINE (add no lore): "
                    f"<<<\n{r.get('text')}\n>>> "
                    "This already happened. Do not contradict it, do not invent explanations "
                    "around it, and do not emit depart or remain for it."
                )
        elif r.get("kind") == "omen":
            beat = str(r.get("line") or r.get("effect") or "").strip()
            lines.append(
                f"Omen. AUTHORITATIVE BEAT: <<<\n{beat}\n>>> "
                "Narrate it in the scenario voice, second person as you. "
                "No dice talk. No actions."
            )
        elif r.get("kind") == "clock":
            beat = str(r.get("line") or r.get("note") or r.get("clock") or "").strip()
            lines.append(
                f"Place clock. AUTHORITATIVE BEAT: <<<\n{beat}\n>>> "
                "Narrate that beat in the scenario voice, second person as you. "
                "Do not paste it verbatim as a brochure. Do not invent a different threat. "
                "No dice talk. No actions."
            )
        elif r.get("kind") == "roll_round":
            pool = r.get("pool") or {}
            pool_s = ", ".join(f"{k} {v}" for k, v in sorted(pool.items())) or "no points"
            lines.append(f"Round rolled for the player: the pool is now {pool_s}.")
            clock = str(r.get("clock") or "").strip()
            if clock:
                lines.append(
                    f"Place clock. AUTHORITATIVE BEAT: <<<\n{clock}\n>>> "
                    "Narrate that beat in the scenario voice, second person as you. "
                    "Do not paste it verbatim as a brochure. Do not invent a different threat. "
                    "No dice talk. Do not emit another action for it."
                )
        elif r.get("kind") == "move":
            if r.get("stayed"):
                continue
            name = r.get("name") or r.get("location")
            desc = str(r.get("description") or "").strip()
            woke = str(r.get("woke") or "").strip()
            if desc:
                lines.append(
                    f"Arrive at {name}. "
                    "PLACE (authoritative facts from the graph — render in second-person "
                    "prose matching VOICE; do not paste as a travel brochure; invent no exits "
                    "or secrets): "
                    f"<<<\n{desc}\n>>> "
                    "Second person as you. Never open with 'You come to'. Do not emit actions."
                )
            else:
                lines.append(
                    f"Return to {name}. "
                    "A brief second-person beat only — do not re-describe the place as if "
                    "new, and do not repeat the location blurb. Do not emit actions."
                )
            if woke:
                lines.append(
                    f"Also true now (must appear in the narration): <<<\n{woke}\n>>>"
                )
        elif r.get("kind") == "take":
            lines.append(f"Take: the player now holds {r.get('name') or r.get('item')}.")
        elif r.get("kind") == "transfer":
            lines.append(f"Transfer: {r.get('item')} moved from {r.get('from')} to {r.get('to')}.")
        elif r.get("kind") in ("damage", "heal"):
            lines.append(f"{r.get('kind').capitalize()}: the target is now at "
                         f"{r.get('new_hp')} HP.")
    for rej in rejections:
        lines.append(f"Rejected: {rej.get('reason')}")
    lines.append(
        "If this was a look, the result is success, partial, or failure. "
        "Narrate only that note. Success names the places, not every tool. "
        "Partial names only the place in the note. Failure names nothing. "
        "If the look was refused because the pool holds no Vision, narrate the "
        "round's dice and the pool, and keep hidden what stays hidden. "
        "If this was an examine, narrate only what that one place held. "
        "Do not invent objects, and do not emit another look. "
        "Emit depart only when the player asked to leave with the captain and a "
        "plea to leave succeeded. Emit remain only when the player told him to go "
        "without them. A knife check is not that plea. Do not invent a success "
        "the engine did not record, and do not say an item changed hands unless "
        "a result says so."
    )
    return " ".join(lines)


def _party_actor(engine: Engine, preferred: str | None = None) -> str | None:
    """Resolve a seated / default PC id (solo ``pc`` or first party member)."""
    if preferred and engine.campaign.entity(preferred):
        return preferred
    if engine.campaign.entity("pc"):
        return "pc"
    for e in engine.campaign.entities.values():
        if e.kind == "pc":
            return e.id
    return None


def _place_already_seen(engine: Engine, text: str, actor: str | None = None) -> str | None:
    """A place the player can already see, if their words name it.

    Looking at that place is an examine, not another roll against the fog.
    """
    who = _party_actor(engine, actor)
    if who is None:
        return None
    scene = engine.scene(who)
    seen = {str(i) for i in (scene.get("features") or [])}
    if not seen:
        return None
    loc = engine.campaign.entities.get(engine.campaign.current_location)
    features = (loc.data.get("features") or []) if loc is not None else []
    low = (text or "").lower()
    for f in features:
        if str(f.get("id") or "") not in seen:
            continue
        keys = [str(f.get("id") or ""), str(f.get("name") or "")]
        keys.extend(str(w) for w in (f.get("words") or []))
        for key in keys:
            if key and re.search(rf"\b{re.escape(key.lower())}\b", low):
                return str(f.get("id"))
    return None


# Words that carry no place-specific meaning: dropping them keeps a crossing match
# to the distinctive part of a location's name (so "the old Corbitt Place" matches
# on "corbitt", and "house" never makes three floors all look like the same place).
_MOVE_STOP = {
    "the", "a", "an", "to", "of", "in", "at", "on", "up", "down", "out",
    "into", "from", "and", "or", "by", "with", "for", "old", "new",
    "house", "place",
}


_KNIFE_SOCIAL_RE = re.compile(
    r"\b(convince|persuade|ask|beg|reason|plead|resolve|insight|talk|give|borrow|hand|please)\b"
    r"|\blet me\b|\bmay i\b|\bcould i\b|\bwould you\b",
    re.IGNORECASE,
)
_KNIFE_SNATCH_RE = re.compile(
    r"\b(finesse|brawn|force|wrench|snatch|grab|steal|yank|wrest|pull)\b",
    re.IGNORECASE,
)


def _mentions_knife(text: str) -> bool:
    return bool(re.search(r"\b(knife|blade)\b", text or "", re.IGNORECASE))


# Information-seeking talk that must use his authored ask line (not freestyle lore).
_CAPTAIN_LORE_ASK_RE = re.compile(
    r"\bwhat do you mean\b|"
    r"\b(?:do you know|can you tell|tell me|ask (?:him|you|the ))\b|"
    r"\b(?:anything (?:i|you) should|should i know|any (?:advice|warning))\b|"
    r"\b(?:what|why|where|how)\b.{0,48}\b(?:fog|bell|town|inspector|jamerson|here|this place)\b|"
    r"\b(?:fog|bell|town|inspector|jamerson)\b.{0,40}\?",
    re.IGNORECASE,
)
_CAPTAIN_NAME_RE = re.compile(r"\b(?:captain|skiffman)\b", re.IGNORECASE)
# Thanks / farewell addressed to him — model narrates; do not dump the ask monologue.
_CAPTAIN_SOCIAL_RE = re.compile(
    r"\b(?:thank(?:s|\s+you)?|cheers|much appreciated|appreciate it|obliged|"
    r"goodbye|farewell|good luck|godspeed|take care)\b",
    re.IGNORECASE,
)


def _player_asks_captain_lore(engine: Engine, text: str, actor: str | None = None) -> bool:
    """True when the player is pressing him for dock/town knowledge.

    The authored ``ask`` line is the source of truth for fog/inspector talk.
    Mere address — "Thank you, Captain" — must not force that monologue; the
    model answers under his knows-list constraints instead.
    """
    who = _party_actor(engine, actor)
    if who is None or engine.captain_state(who) != "here":
        return False
    raw = text or ""
    if _mentions_knife(raw):
        return False
    if _PASSAGE_RE.search(raw) or _SEND_HIM_RE.search(raw):
        return False
    if player_wants_to_look(raw) or player_wants_to_glance(raw):
        return False
    if player_wants_to_take(raw) or player_wants_to_move(raw):
        return False
    if _documents_named(engine, raw):
        return False
    if _CAPTAIN_SOCIAL_RE.search(raw) and not _CAPTAIN_LORE_ASK_RE.search(raw):
        return False
    if _CAPTAIN_LORE_ASK_RE.search(raw):
        return True
    # "Captain, what's going on?" — named + question, not pure thanks.
    return bool(_CAPTAIN_NAME_RE.search(raw) and "?" in raw)


_EXTINGUISH_RE = re.compile(r"\b(?:put out|blow out|snuff(?: out)?|extinguish|douse)\b", re.IGNORECASE)
_RELIGHT_RE = re.compile(r"\b(?:relight|re-light|rekindle|light (?:the|my|it|up)|strike a match)\b",
                         re.IGNORECASE)


def _light_change_asked(engine: Engine, text: str, actor: str) -> tuple[str, str] | None:
    """``("extinguish" | "relight", item_id)`` when the words put out or light a source in reach."""
    raw = text or ""
    verb = "extinguish" if _EXTINGUISH_RE.search(raw) else "relight" if _RELIGHT_RE.search(raw) else ""
    if not verb:
        return None
    ent = engine.campaign.entity(actor)
    if ent is None:
        return None
    sources = engine._active_light_sources(ent)
    carried = [str(c.get("id")) for c in ent.inventory if isinstance(c, dict)]
    for item_id in carried:
        world = engine._world_item(item_id)
        if world is not None and int(world.data.get("light") or 0) > 0 \
                and not any(s["id"] == item_id for s in sources):
            sources.append({"id": item_id, "name": world.name,
                            "lit": world.data.get("lit") is not False})
    wanted_lit = verb == "extinguish"
    named = [s for s in sources if text_names_item(raw, s["id"], s["name"])]
    pool = named or [s for s in sources if s.get("held")] or sources
    for src in pool:
        if bool(src.get("lit")) == wanted_lit and engine.campaign.entity(src["id"]) is not None:
            return verb, src["id"]
    return None


_SPEECH_RE = re.compile(
    r"\b(?:ask|asks|asking|tell|talk|speak|say|question|beg|plead|persuade|convince|"
    r"greet|thank|chat|inquire|enquire)\b",
    re.IGNORECASE,
)
_PRONOUN_RE = re.compile(r"\b(?:him|her|them)\b", re.IGNORECASE)


def _addresses_npc(engine: Engine, text: str) -> bool:
    """True when the player is speaking to someone, not searching the place.

    Talking costs no Vision, so a social turn must not carry a ``look``.
    """
    raw = text or ""
    if not _SPEECH_RE.search(raw):
        return False
    here = engine.campaign.current_location
    for e in engine.campaign.entities.values():
        if e.kind != "npc":
            continue
        if text_names_item(raw, e.id, e.name):
            return True
        if e.id == "the-captain" and _CAPTAIN_NAME_RE.search(raw):
            return True
        if _PRONOUN_RE.search(raw) and e.data.get("location") == here:
            return True
    return False


def _knife_approach(text: str) -> str | None:
    """Which act the words are, without the player having to name the stat.

    Asking or convincing is one act. Grabbing the blade is the other. Naming
    neither leaves the knife where it is; the reply does not roll.
    """
    if not _mentions_knife(text):
        return None
    social = _KNIFE_SOCIAL_RE.search(text or "")
    snatch = _KNIFE_SNATCH_RE.search(text or "")
    take = re.search(r"\btake\b", text or "", re.IGNORECASE)
    # Route words, not stats: the engine maps ``ask`` / ``force`` onto the
    # scenario's authored abilities (Insight / Brawn in the Bell's Red Requiem).
    if snatch and not social:
        return "force"
    if social and not snatch:
        return "ask"
    if snatch and social:
        return "force"
    if take and not social:
        return "force"
    if take and social:
        return "ask"
    return None


_INSPECT_RE = re.compile(
    r"\b(study|examine|open|search|check|peer|pry|lift|unseal|inspect|force)\b"
    r"|\blook (?:at|in|into|inside|closer|over)\b",
    re.IGNORECASE,
)
_READ_VERB_RE = re.compile(
    r"\b(?:read|reads|reading|peruse|perusing|unfold|unfurl|study|examine|inspect|open|check)\b"
    r"|\blook (?:at|over|through)\b",
    re.IGNORECASE,
)
_PASSAGE_RE = re.compile(
    r"\b(cast off|take me|get me off|leave with (?:him|you)|come with you|"
    r"let'?s go|get in the (?:skiff|boat)|back in the (?:skiff|boat)|take us)\b",
    re.IGNORECASE,
)
_SEND_HIM_RE = re.compile(
    r"\b(go without me|leave me|send him|you go|i(?:'ll| will) stay|"
    r"stay behind|cast off without)\b",
    re.IGNORECASE,
)
_EMPTY_GAZE_RE = re.compile(
    r"nothing else|nothing stirs|holds your gaze|swallowed|lost to the fog|cannot see",
    re.IGNORECASE,
)
# The model often pockets a thing the engine only revealed. That sentence is not the scene.
_FALSE_HOLD_RE = re.compile(
    r"\b(?:pocket(?:s|ed)?|tuck(?:s|ed)?|stash(?:es|ed)?)\b"
    r"|\bslip(?:s|ped)?\b.{0,48}\b(?:into|in)\b"
    r"|\binto your (?:coat|pocket|pack)\b"
    r"|\bin your hand\b",
    re.IGNORECASE,
)


def _feature_record(engine: Engine, feature_id: str) -> dict:
    loc = engine.campaign.entities.get(engine.campaign.current_location or "")
    for feature in ((loc.data.get("features") or []) if loc is not None else []):
        if str(feature.get("id") or "") == feature_id:
            return feature
    return {}


def _asked_to_inspect(text: str, feature_id: str, feature_name: str = "") -> bool:
    """True when the words ask to study one place, not merely mention it."""
    if not _INSPECT_RE.search(text or ""):
        return False
    return text_names_item(text, feature_id, feature_name or feature_id)


def _player_wants_to_read(text: str) -> bool:
    """True when the words ask to read a page, not merely mention it."""
    return bool(_READ_VERB_RE.search(text or ""))


def _documents_named(engine: Engine, text: str, actor: str | None = None) -> list:
    """Pages named in the words. The engine still refuses one they cannot see."""
    if not _player_wants_to_read(text):
        return []
    who = _party_actor(engine, actor)
    pc = engine.campaign.entity(who) if who else None
    matched = []
    for obj in engine.campaign.entities.values():
        if obj.kind != "object" or not engine._page_note(obj):
            continue
        if pc is not None and not engine._can_read(pc, obj):
            continue
        if text_names_item(text, obj.id, obj.name):
            matched.append(obj.id)
    return matched


def _player_wants_passage(text: str) -> bool:
    """They are asking him to take them off the dock."""
    if _knife_approach(text):
        return False
    return bool(_PASSAGE_RE.search(text or ""))


def _player_wants_him_gone(text: str) -> bool:
    """They are telling him to leave them on the dock."""
    if _knife_approach(text):
        return False
    return bool(_SEND_HIM_RE.search(text or ""))


def _drop_unasked_departure(text: str, actions: list) -> list:
    """Depart and remain are the captain's scene, not a knife request or a look."""
    kept = []
    for action in actions:
        kind = action.get("type")
        if kind == "depart" and not _player_wants_passage(text):
            continue
        if kind == "remain" and not _player_wants_him_gone(text):
            continue
        kept.append(action)
    return kept


_PLACEHOLDER_RE = re.compile(
    r"<|>|Ways out|Objects here|Pages they can read|\bid from\b|\bfrom Ways\b",
    re.IGNORECASE,
)


def _is_prompt_placeholder(value) -> bool:
    """True when the model copied a prompt example instead of a real id."""
    if value is None:
        return False
    s = str(value).strip()
    if not s:
        return True
    return bool(_PLACEHOLDER_RE.search(s))


def _drop_placeholder_actions(actions: list) -> list:
    """Drop moves/takes/etc. whose ids are still angle-bracket prompt templates."""
    kept = []
    for action in actions:
        if not isinstance(action, dict):
            continue
        kind = action.get("type")
        if kind == "move" and _is_prompt_placeholder(action.get("location")):
            continue
        if kind == "check" and _is_prompt_placeholder(action.get("ability")):
            continue
        if kind in ("take", "read", "examine", "use_ability", "equip", "unequip",
                    "improvise") and _is_prompt_placeholder(
                action.get("item") or action.get("feature") or action.get("target")):
            continue
        if kind in ("transfer", "damage", "heal", "attack", "strike") and any(
                _is_prompt_placeholder(action.get(k))
                for k in ("item", "from", "to", "target")):
            continue
        kept.append(action)
    return kept


def _talk_is_performed(results: list) -> bool:
    """True when talk results leave speech to the GM (Mnestic ceiling), not a canned line."""
    talks = [r for r in results if r.get("kind") == "talk"]
    if not talks:
        return False
    return all(r.get("perform") or not str(r.get("text") or "").strip() for r in talks)


_NPC_LINE_RE = re.compile(
    r'^(\s*)([A-Z][\w.\'\-]+(?:\s+[A-Z][\w.\'\-]+){0,3})\s*:\s*["“](.+?)["”]\s*$',
    re.MULTILINE,
)


def _ground_performed_talk(campaign, narration: str, mirror=None) -> str:
    """Post-check NPC quotes against each speaker's Mnestic/graph ceiling."""
    from .graph import ground_npc_speech, ground_text

    text = ground_text(campaign, narration or "", mirror=mirror)
    if not text.strip():
        return ""

    def _npc_id(name: str) -> str | None:
        want = (name or "").strip().lower()
        for e in campaign.entities.values():
            if e.kind != "npc":
                continue
            full = (e.name or "").strip().lower()
            if want == full or want == full.split()[-1] or full.split()[-1] in want:
                return e.id
        return None

    parts = []
    last = 0
    for match in _NPC_LINE_RE.finditer(text):
        parts.append(text[last:match.start()])
        indent, who, quote = match.group(1), match.group(2), match.group(3)
        npc_id = _npc_id(who)
        cleaned = ground_npc_speech(campaign, quote, npc_id, mirror=mirror) if npc_id else quote
        if cleaned.strip():
            parts.append(f'{indent}{who}: "{cleaned}"')
        last = match.end()
    parts.append(text[last:])
    return "".join(parts).strip()


def _align_narration(narration: str, results: list) -> str:
    """The engine's result is the scene. A sentence that denies it does not stay.

    Authoritative talk (knife/plea/stay), depart, and remain own the beat.
    Performed talk keeps the model's reply — constrained by the Mnestic ceiling.
    Glance keeps the model's colour unless that colour says the dock is empty
    of what the glance just found.
    """
    kinds = {r.get("kind") for r in results}
    # Knife / plea / stay and cast-off already have the engine's sentence.
    if kinds & {"depart", "remain"}:
        return ""
    if "talk" in kinds and not _talk_is_performed(results):
        return ""
    text = narration or ""
    sentences = re.split(r"(?<=[.!?])\s+", text)
    if "glance" in kinds and _EMPTY_GAZE_RE.search(text):
        sentences = [s for s in sentences if not _EMPTY_GAZE_RE.search(s)]
    if "take" not in kinds:
        sentences = [s for s in sentences if not _FALSE_HOLD_RE.search(s)]
    return " ".join(s for s in sentences if s.strip()).strip()


def _drop_scripted_frame_holding(narration: str, results: list) -> str:
    """A successful Frame move is the beat. The scripted holding line is leftover."""
    if not any(r.get("kind") == "quorum_move" and r.get("ok", True) for r in results):
        return narration or ""
    text = (narration or "").strip()
    if not text or text == SCRIPTED_HOLDING:
        return ""
    if SCRIPTED_HOLDING in text:
        return text.replace(SCRIPTED_HOLDING, "").strip()
    return text


def _revealed_item_named(engine: Engine, text: str, actor: str | None = None) -> str | None:
    """The one revealed object here that the player is trying to pick up."""
    if not player_wants_to_take(text):
        return None
    who = _party_actor(engine, actor)
    if who is None:
        return None
    try:
        scene = engine.scene(who)
    except Exception:
        return None
    revealed = {str(i) for i in (scene.get("revealed") or [])}
    matched = []
    for obj in engine._here_objects():
        if obj.id not in revealed or obj.data.get("improvised"):
            continue
        holder = str(obj.data.get("held_by") or "")
        if holder and holder != who:
            continue
        if text_names_item(text, obj.id, obj.name):
            matched.append(obj.id)
    return matched[0] if len(matched) == 1 else None


def _exit_named(engine: Engine, text: str) -> str | None:
    """The one reachable exit the player's words name, if they name exactly one.

    Movement is an engine event: the model must emit a ``move``, but a small model
    narrates a crossing without emitting it. This pairs the player's intent with the
    graph — only a place the current location actually has an exit to is a candidate,
    and an ambiguous crossing (zero or two-or-more matches) is left to the engine,
    not guessed by the session.
    """
    low = re.sub(r"[^a-z0-9]+", " ", (text or "").lower()).strip()
    if not low:
        return None
    current = engine.campaign.current_location
    here = engine.campaign.entities.get(current) if current else None
    exits = (here.data.get("exits") if here is not None else None) or []
    matched: list[str] = []
    for dest_id in exits:
        dest = engine.campaign.entities.get(dest_id)
        if dest is None or dest_id == current:
            continue
        # Prefer the authored name even when the player UI still shows "Unknown".
        label = " ".join(
            part for part in (dest_id, dest.name or "", str((dest.data or {}).get("label") or ""))
            if part and str(part).lower() != "unknown"
        )
        raw = re.split(r"[^a-z0-9]+", label.lower())
        toks = {t for t in raw if t and t not in _MOVE_STOP and len(t) > 2}
        if not toks:
            continue
        # Whole-name phrase match first (castle falkenrath), then any distinctive token.
        phrase = " ".join(t for t in raw if t and t not in _MOVE_STOP)
        if phrase and phrase in low:
            if dest_id not in matched:
                matched.append(dest_id)
            continue
        if any(re.search(rf"\b{re.escape(t)}\b", low) for t in toks):
            if dest_id not in matched:
                matched.append(dest_id)
    return matched[0] if len(matched) == 1 else None


def submit_procedure(host, body: dict, *, seat: str, role: str = "player") -> dict:
    """Run one procedure command for the seat this session already authenticated.

    The body cannot name a seat or a role. The GM view is the granted role,
    not a seat id the client wrote.
    """
    from .procedures import ProcedureError

    if not isinstance(body, dict) or "seat" in body or "role" in body:
        raise ProcedureError("denied")
    if role == "gm":
        who = "gm"
    else:
        who = str(seat or "")
        if not who or who == "gm":
            raise ProcedureError("denied")
    return host.accept_offer(body, seat=who)


def procedure_view(host, *, seat: str, role: str = "player") -> dict:
    """The committed result, projected for this session's seat and role."""
    from .procedures import ProcedureError

    if role == "gm":
        who = "gm"
    else:
        who = str(seat or "")
        if not who or who == "gm":
            raise ProcedureError("denied")
    shown = dict(host.view(who))
    hidden = set(shown.get("hidden") or [])
    shown["outputs"] = {
        key: value for key, value in (shown.get("outputs") or {}).items() if key not in hidden
    }
    shown["values"] = {
        key: value for key, value in (shown.get("values") or {}).items() if key not in hidden
    }
    return shown


def _restore_campaign(live, snapshot) -> None:
    """Put the snapshot back without replacing the campaign or its entities.

    Callers often keep the entity they just read. A new campaign object would
    leave those references pointing at the attempt.
    """
    for key, value in snapshot.__dict__.items():
        if key == "entities":
            continue
        setattr(live, key, deepcopy(value))
    for key in list(live.entities):
        if key not in snapshot.entities:
            del live.entities[key]
    for key, saved in snapshot.entities.items():
        current = live.entities.get(key)
        if current is None:
            live.entities[key] = deepcopy(saved)
            continue
        current.id = saved.id
        current.kind = saved.kind
        current.name = saved.name
        current.data = deepcopy(saved.data)


@contextmanager
def atomic_play(engine: Engine):
    """Commit the resulting campaign and its action log together, or neither.

    A nested call joins the transaction already opened for this action.
    """
    store = getattr(engine, "store", None)
    with getattr(store, "_writer", nullcontext()):
        campaign = getattr(engine, "campaign", None)
        if campaign is None or getattr(store, "_tx_depth", 0):
            yield
            return
        snapshot = deepcopy(campaign)
        roller = getattr(engine, "roller", None)
        roller_state = roller.capture() if hasattr(roller, "capture") else None
        try:
            if store is None:
                yield
            else:
                with store.transaction():
                    yield
        except Exception:
            _restore_campaign(campaign, snapshot)
            if roller_state is not None and hasattr(roller, "restore"):
                roller.restore(roller_state)
            raise


def execute_action(spec: dict, engine: Engine, *, chooser: str | None = None) -> dict:
    """Run one action spec through the engine. Returns a result dict.

    A spec that breaks the rules raises an :class:`EngineError` (caught by the
    caller), which is how a rejected action is surfaced *without* changing state.
    When ``engine.store`` is set, the resulting state, including an outstanding
    choice and the saved roller, commits with this step's receipt and replay
    entry. A log failure rolls that attempt back. A refusal leaves the campaign
    unchanged.

    A repeated ``command_id`` returns the stored outcome. That includes a rules
    refusal: the same player request raises the same error and does not run
    again, even if the campaign has changed since. The offer view, timestamps,
    and other host context are not part of that request. A different player
    payload is a conflict. A crash before that outcome is stored leaves the id
    free so the retry can run, and it leaves no replay entry. A rules refusal
    and its replay entry commit together.
    """
    # Serialize from the receipt lookup through rollback and refusal recording.
    # A nested action on this thread still belongs to its enclosing turn.
    previous = getattr(engine, "_in_seated_command", False)
    engine._in_seated_command = True
    try:
        return _execute_action_command(spec, engine, chooser=chooser)
    finally:
        engine._in_seated_command = previous


def _execute_action_command(spec: dict, engine: Engine, *, chooser: str | None = None) -> dict:
    store = getattr(engine, "store", None)
    with getattr(store, "_writer", nullcontext()):
        command_id, digest = _command_identity(spec)
        prior = replay_seated(engine, spec)
        if prior is not None:
            return prior
        prior = _replay_host_settled(engine, spec)
        if prior is not None:
            if "ok" not in prior:
                prior = {"ok": True, **prior}
            return prior
        pending = _roll_pending(engine)
        if pending is not None:
            if not _same_parked_command(spec, pending):
                saved = pending.get("spec")
                if command_id and command_id == _command_identity(saved)[0]:
                    # The pending command already owns this id. Recording a
                    # refusal under it would prevent the original from finishing.
                    raise EngineError("command payload conflict")
                message = "Waiting for the roll"
                _commit_refusal(engine, spec, command_id, digest, message, chooser)
                raise EngineError(message)
            if getattr(engine, "stop_at_roll_pause", False):
                return _waiting_roll_receipt(engine, pending, command_id)
            stored_spec = _settled_request(engine, spec)
            held_host = _hold_host_state(engine)
            try:
                result = _finish_parked_command(
                    engine, spec, pending, chooser=chooser,
                    command_id=command_id, digest=digest,
                )
                _remember_host_settled(engine, command_id, stored_spec, result)
                return result
            except EngineError:
                _restore_host_state(engine, held_host)
                raise
            except Exception:
                _restore_host_state(engine, held_host)
                raise
        parked = None
        stored_spec = _settled_request(engine, spec)
        held_host = _hold_host_state(engine)
        try:
            with atomic_play(engine):
                engine.hold_roll_pause = True
                try:
                    result = _execute_action_body(spec, engine)
                except RollParked:
                    result = _waiting_roll_receipt(engine, _roll_pending(engine), command_id)
                finally:
                    engine.hold_roll_pause = False
                parked = _roll_pending(engine)
                if parked is not None:
                    parked["spec"] = {
                        key: value for key, value in spec.items()
                        if key not in _EXECUTION_CONTEXT
                    }
                    engine._save()
                    _commit_play_step(
                        engine, spec, ok=True, chooser=chooser,
                        receipt=_stored_receipt(engine, result, command_id),
                    )
                else:
                    _remember_host_settled(engine, command_id, stored_spec, result)
                    _commit_play_step(
                        engine, spec, ok=True, chooser=chooser,
                        receipt=_stored_receipt(engine, result, command_id),
                        command_id=command_id, digest=digest, result=result,
                    )
        except EngineError as exc:
            _restore_host_state(engine, held_host)
            # A missing executor is not a ruling. The same command id works once it is back.
            if str(exc) != "command payload conflict" and not host_unavailable(exc):
                _commit_refusal(engine, spec, command_id, digest, str(exc), chooser)
            raise
        except ExecutorUnavailable as exc:
            _restore_host_state(engine, held_host)
            raise EngineError(str(exc)) from exc
        except Exception:
            _restore_host_state(engine, held_host)
            raise
        # The pause is already committed. A later draw or finish error must
        # leave that pause and the original command id free for the same retry.
        if parked is None:
            return result
        if getattr(engine, "stop_at_roll_pause", False):
            return result
        held_host = _hold_host_state(engine)
        try:
            result = _finish_parked_command(
                engine, spec, parked, chooser=chooser,
                command_id=command_id, digest=digest,
            )
            _remember_host_settled(engine, command_id, stored_spec, result)
            return result
        except EngineError:
            _restore_host_state(engine, held_host)
            raise
        except Exception:
            _restore_host_state(engine, held_host)
            raise


def _settled_request(engine: Engine, spec: dict) -> dict:
    """Record the decision and actor an omitted answer or cancel actually resolved."""
    if not isinstance(spec, dict):
        return spec
    stored = dict(spec)
    if spec.get("type") in ("procedure_answer", "procedure_cancel"):
        pending = engine.campaign.procedure_state.get("pending") if isinstance(
            engine.campaign.procedure_state, dict) else None
        if isinstance(pending, dict):
            if not stored.get("decision") and pending.get("decision"):
                stored["decision"] = pending["decision"]
            if not stored.get("actor") and pending.get("actor"):
                stored["actor"] = pending["actor"]
    elif spec.get("type") == "kernel_action" and not stored.get("actor"):
        stored["actor"] = "pc"
    return stored


def _hold_host_state(engine: Engine):
    """Copy presence before a command writes a receipt the campaign has not committed."""
    host = getattr(engine, "session_host", None)
    if host is None or not isinstance(getattr(host, "state", None), dict):
        return None
    return host.hold()


def _restore_host_state(engine: Engine, held) -> None:
    """A failed settlement leaves the command retryable and writes no receipt."""
    host = getattr(engine, "session_host", None)
    if host is None or held is None:
        return
    host.state = held


def _remember_host_settled(engine: Engine, command_id: str | None, spec: dict, result: dict) -> None:
    """Keep the wrapped action result with the host receipt until the campaign commit."""
    host = getattr(engine, "session_host", None)
    remember = getattr(host, "remember_settled", None)
    if command_id and callable(remember) and isinstance(result, dict):
        remember(command_id, spec, result)


def _replay_host_settled(engine: Engine, spec: dict) -> dict | None:
    """The committed host receipt still replays when the stored digest omitted a field."""
    command_id, _digest = _command_identity(spec)
    host = getattr(engine, "session_host", None)
    replay = getattr(host, "replay_settled", None)
    if not command_id or not callable(replay):
        return None
    return replay(command_id, spec)


def replay_seated(engine: Engine, spec: dict) -> dict | None:
    """The stored outcome of this command id, or None if it has not been settled.

    A stored rules refusal is raised again. The same id with a different payload
    conflicts. The returned success is a copy marked ``duplicate`` so a desk can
    avoid writing the turn a second time.
    """
    command_id, digest = _command_identity(spec)
    if not command_id:
        return None
    # A draft writes nothing itself. The host knows which actor and
    # decision it supplied when the desk settled an answer or cancellation.
    if isinstance(getattr(engine, "_deferred_play_commits", None), list):
        settled = _replay_host_settled(engine, spec)
        if settled is not None:
            return {"ok": True, **settled}
    prior = _stored_command(engine, command_id)
    if prior is None:
        return None
    if prior["digest"] != digest:
        # A desk answer names the decision. A later execute_action retry may omit
        # it. The host receipt treats that omission as the same command.
        settled = _replay_host_settled(engine, spec)
        if settled is not None:
            if isinstance(settled, dict) and settled.get("ok") is False:
                raise EngineError(str(settled.get("error") or "refused"))
            if not isinstance(settled, dict):
                return settled
            delivered = dict(settled)
            delivered["duplicate"] = True
            if "ok" not in delivered:
                delivered["ok"] = True
            return delivered
        raise EngineError("command payload conflict")
    result = prior["result"]
    if isinstance(result, dict) and result.get("ok") is False:
        raise EngineError(str(result.get("error") or "refused"))
    if not isinstance(result, dict):
        return result
    delivered = dict(result)
    delivered["duplicate"] = True
    return delivered


# The host rebuilds these around a seated request. They are not the player's payload.
_EXECUTION_CONTEXT = frozenset({
    "view",
    "listeners",
    "break_after_pay",
    "facts",
    "rolls",
    "digest",
    "ts",
    "timestamp",
    "updated_at",
    "created_at",
    "captured_at",
})


def _command_identity(spec: dict) -> tuple[str | None, str | None]:
    """The command id and a digest of the player's request.

    The same id with the same request replays, including when the host attaches
    a new offer view or a timestamp. A different request conflicts.
    """
    command_id = spec.get("command_id") if isinstance(spec, dict) else None
    if not isinstance(command_id, str) or not command_id:
        return None, None
    payload = {
        key: value for key, value in spec.items()
        if key != "command_id" and key not in _EXECUTION_CONTEXT
    }
    return command_id, digest_of(payload)


def _stored_command(engine: Engine, command_id: str):
    store = getattr(engine, "store", None)
    campaign = getattr(engine, "campaign", None)
    if store is None or campaign is None or not hasattr(store, "seated_command"):
        return None
    return store.seated_command(campaign.id, command_id)


def _remember_command(engine: Engine, command_id: str, kind: str, digest: str, result: dict) -> None:
    store = getattr(engine, "store", None)
    campaign = getattr(engine, "campaign", None)
    if store is None or campaign is None or not hasattr(store, "remember_seated_command"):
        return
    try:
        store.remember_seated_command(campaign.id, command_id, kind, digest, result)
    except sqlite3.IntegrityError as exc:
        raise EngineError("command payload conflict") from exc


def _commit_refusal(
    engine: Engine, spec: dict, command_id: str | None, digest: str | None,
    message: str, chooser: str | None,
) -> None:
    """Store a rules refusal and its replay entry together.

    An infrastructure failure is not recorded here. If this write fails, the
    transaction rolls both back and the command id stays free.
    """
    store = getattr(engine, "store", None)
    campaign = getattr(engine, "campaign", None)
    if campaign is None:
        return
    if store is None or isinstance(getattr(engine, "_deferred_play_commits", None), list):
        _defer_play_commit(
            engine, spec, ok=False, error=message, chooser=chooser,
            receipt={"ok": False, "error": message},
            command_id=command_id, digest=digest,
            result={"ok": False, "error": message} if command_id and digest else None,
        )
        return
    if not hasattr(store, "transaction"):
        return
    with store.transaction():
        _commit_play_step(
            engine, spec, ok=False, error=message, chooser=chooser,
            receipt={"ok": False, "error": message},
            command_id=command_id, digest=digest,
            result={"ok": False, "error": message} if command_id and digest else None,
        )


def _fingerprint(campaign) -> dict | None:
    from .playtest_stats import seated_fingerprint

    return seated_fingerprint(campaign)


def _stored_receipt(engine: Engine, result: dict, command_id: str | None = None) -> dict:
    """The outcome this step committed, including an outstanding choice it left open."""
    receipt = dict(result) if isinstance(result, dict) else {"result": result}
    receipt.pop("own", None)
    campaign = getattr(engine, "campaign", None)
    raw = campaign.procedure_state if campaign is not None else None
    state = raw if isinstance(raw, dict) else {}
    pending = state.get("pending") if isinstance(state.get("pending"), dict) else None
    decision = pending.get("decision") if pending else None
    if decision and "decision" not in receipt:
        receipt["decision"] = decision
    if pending and pending.get("kind") == "waiting_roll":
        receipt["status"] = "waiting_roll"
    if command_id and "id" not in receipt:
        receipt["id"] = command_id
    return receipt


def _defer_play_commit(
    engine: Engine, spec: dict, *, ok: bool, error: str | None = None,
    chooser: str | None = None, receipt: dict | None = None,
    command_id: str | None = None, digest: str | None = None,
    result: dict | None = None, waiting_seq: int | None = None,
) -> None:
    """Keep a live-table draft receipt until the campaign commit publishes it.

    ``waiting_seq`` names the parked log row that this outcome replaces.
    """
    pending = getattr(engine, "_deferred_play_commits", None)
    if not isinstance(pending, list):
        return
    state = _fingerprint(getattr(engine, "campaign", None))
    before = getattr(engine, "_rolls_before_draft", 0)
    if before and isinstance(state, dict) and isinstance(state.get("rolls"), list):
        # Earlier rolls are in earlier rows. Repeating them in every row would
        # make a long game's save grow with the square of its length.
        state = dict(state, rolls=state["rolls"][before:], rolls_before=before)
    pending.append({
        "spec": dict(spec) if isinstance(spec, dict) else spec,
        "ok": ok,
        "error": error,
        "chooser": chooser,
        "receipt": dict(receipt) if isinstance(receipt, dict) else receipt,
        "command_id": command_id,
        "digest": digest,
        "result": dict(result) if isinstance(result, dict) else result,
        "state": state,
        "waiting_seq": waiting_seq,
    })


def _commit_play_step(
    engine: Engine, spec: dict, *, ok: bool, error: str | None = None,
    chooser: str | None = None, receipt: dict | None = None,
    command_id: str | None = None, digest: str | None = None,
    result: dict | None = None,
) -> None:
    """Write the receipt, replay entry, and command identity together."""
    store = getattr(engine, "store", None)
    campaign = getattr(engine, "campaign", None)
    if campaign is None:
        return
    stored = receipt
    if stored is not None:
        raw_id = spec.get("command_id") if isinstance(spec, dict) else None
        if isinstance(raw_id, str) and raw_id and "id" not in stored:
            stored = dict(stored)
            stored["id"] = raw_id
    if store is None or isinstance(getattr(engine, "_deferred_play_commits", None), list):
        _defer_play_commit(
            engine, spec, ok=ok, error=error, chooser=chooser, receipt=stored,
            command_id=command_id, digest=digest, result=result,
        )
        return
    if hasattr(store, "commit_play_step"):
        try:
            store.commit_play_step(
                campaign.id, spec, ok=ok, error=error, chooser=chooser,
                state=_fingerprint(campaign), receipt=stored,
                command_id=command_id, kind=spec.get("type") or "",
                digest=digest, result=result,
            )
        except sqlite3.IntegrityError as exc:
            raise EngineError("command payload conflict") from exc
        return
    _log_action(
        engine, spec, ok=ok, error=error, chooser=chooser, receipt=stored,
    )
    if command_id and digest and result is not None:
        _remember_command(engine, command_id, spec.get("type") or "", digest, result)


def _log_action(
    engine: Engine, spec: dict, *, ok: bool, error: str | None = None,
    chooser: str | None = None, receipt: dict | None = None,
) -> None:
    store = getattr(engine, "store", None)
    campaign = getattr(engine, "campaign", None)
    if store is None or campaign is None:
        return
    if receipt is None:
        stored = None
    else:
        command_id = spec.get("command_id") if isinstance(spec, dict) else None
        if isinstance(command_id, str) and command_id and "id" not in receipt:
            stored = dict(receipt)
            stored["id"] = command_id
        else:
            stored = receipt
    store.append_action(
        campaign.id, spec, ok=ok, error=error, chooser=chooser,
        state=_fingerprint(campaign), receipt=stored,
    )


def _roll_pending(engine: Engine) -> dict | None:
    state = getattr(getattr(engine, "campaign", None), "procedure_state", None)
    pending = state.get("pending") if isinstance(state, dict) else None
    if isinstance(pending, dict) and pending.get("kind") == "waiting_roll":
        return pending
    return None


def _same_parked_command(spec: dict, pending: dict) -> bool:
    saved = pending.get("spec") if isinstance(pending.get("spec"), dict) else None
    if not isinstance(spec, dict) or saved is None:
        return False
    command_id, digest = _command_identity(spec)
    saved_id, saved_digest = _command_identity(saved)
    if command_id or saved_id:
        return command_id == saved_id and digest == saved_digest
    left = {key: value for key, value in spec.items() if key not in _EXECUTION_CONTEXT}
    right = {key: value for key, value in saved.items() if key not in _EXECUTION_CONTEXT}
    return left == right


def _waiting_roll_receipt(engine: Engine, pending: dict | None, command_id: str | None) -> dict:
    receipt = {
        "ok": True,
        "kind": (pending or {}).get("route") or "waiting_roll",
        "status": "waiting_roll",
        "outcome": {"id": "waiting", "label": "Waiting for the roll"},
    }
    if command_id:
        receipt["id"] = command_id
    if pending and pending.get("decision"):
        receipt["decision"] = pending["decision"]
    return receipt


def _waiting_action_seq(engine: Engine) -> int | None:
    store = getattr(engine, "store", None)
    campaign = getattr(engine, "campaign", None)
    if store is None or campaign is None:
        return None
    lookup = getattr(store, "waiting_roll_seq", None)
    if callable(lookup):
        found = lookup(campaign.id)
        return None if found is None else int(found)
    if not hasattr(store, "load_action_log"):
        return None
    for row in reversed(store.load_action_log(campaign.id)):
        receipt = row.get("receipt") if isinstance(row.get("receipt"), dict) else {}
        if receipt.get("status") == "waiting_roll":
            return int(row["seq"])
    return None


class _ParkedRoller:
    """Transport for one parked command's physical draws, not a rules evaluator."""

    def __init__(self, roller, pending, checkpoint):
        self.roller = roller
        journal = pending.get("roll_journal") or {}
        self.draws = list(journal.get("draws") or [])
        self.index = 0
        self.checkpoint = checkpoint
        saved_state = journal.get("roller_state")
        restore = getattr(roller, "restore", None)
        if self.draws and isinstance(saved_state, dict) and callable(restore):
            restore(saved_state)

    def __getattr__(self, name):
        return getattr(self.roller, name)

    def roll(self, formula):
        if self.index < len(self.draws):
            saved = self.draws[self.index]
            if saved["formula"] != formula:
                raise EngineError("The saved dice do not match the requested roll")
            rolled = Roll(formula, tuple(saved["dice"]), saved["modifier"], tuple(saved["kept"]))
        else:
            rolled = self.roller.roll(formula)
            dice = getattr(rolled, "dice", None)
            if not isinstance(dice, (list, tuple)):
                dice = (rolled.total,)
            kept = getattr(rolled, "kept", ())
            if not isinstance(kept, (list, tuple)):
                kept = ()
            modifier = getattr(rolled, "modifier", 0)
            if not isinstance(modifier, int) or isinstance(modifier, bool):
                modifier = 0
            self.draws.append({
                "formula": formula, "dice": list(dice),
                "modifier": modifier, "kept": list(kept),
            })
            capture = getattr(self.roller, "capture", None)
            state = capture() if callable(capture) else None
            self.checkpoint({"draws": self.draws, "roller_state": state})
        self.index += 1
        return rolled


def _finish_parked_command(
    engine: Engine, spec: dict, pending: dict, *, chooser: str | None,
    command_id: str | None, digest: str | None,
) -> dict:
    """Checkpoint physical dice against the pause before settling the outcome."""
    seq = _waiting_action_seq(engine)
    store = engine.store
    campaign = engine.campaign
    paused = deepcopy(campaign)
    roller = engine.roller
    capture = getattr(roller, "capture", None)
    roller_state = capture() if callable(capture) else None
    results = list(engine._results)
    persist = engine.persist

    def checkpoint(journal):
        row = paused.procedure_state["pending"]
        previous = row.get("roll_journal")
        row["roll_journal"] = deepcopy(journal)
        try:
            if persist and store is not None:
                store.save(paused)
        except Exception:
            if previous is None:
                row.pop("roll_journal")
            else:
                row["roll_journal"] = previous
            raise

    try:
        # Settlement may stage gameplay before requesting another draw. Save only
        # the previous pause plus the dice until the outcome and receipt can commit.
        engine.roller = transport = _ParkedRoller(roller, pending, checkpoint)
        engine.persist = False
        result = engine.finish_parked_roll()
        if transport.index != len(transport.draws):
            raise EngineError("The saved dice do not match the requested roll")
        engine.roller = roller
        engine.persist = persist
        with atomic_play(engine):
            engine._save()
            _log_finished_roll(engine, seq, spec, result, chooser, command_id, digest)
    except Exception:
        _restore_campaign(campaign, paused)
        restore = getattr(roller, "restore", None)
        if roller_state is not None and callable(restore):
            restore(roller_state)
        engine._results[:] = results
        raise
    finally:
        engine.roller = roller
        engine.persist = persist
    return result


def _log_finished_roll(engine, seq, spec, result, chooser, command_id, digest):
    store = engine.store
    campaign = engine.campaign
    receipt = _stored_receipt(engine, result, command_id)
    if store is not None and seq is not None:
        last = getattr(store, "last_action_seq", None)
        if callable(last):
            later = int(last(campaign.id) or 0) > seq
        else:
            later = any(int(row["seq"]) > seq for row in store.load_action_log(campaign.id))
        if not later and isinstance(getattr(engine, "_deferred_play_commits", None), list):
            _defer_play_commit(
                engine, spec, ok=True, chooser=chooser, receipt=receipt,
                command_id=command_id, digest=digest, result=result, waiting_seq=seq,
            )
            return
        if not later:
            store.finish_waiting_step(
                campaign.id, seq, spec,
                state=_fingerprint(campaign), receipt=receipt,
                command_id=command_id, kind=spec.get("type") or "",
                digest=digest, result=result,
            )
            return
        if isinstance(receipt, dict) and command_id:
            receipt = dict(receipt, id=f"{command_id}:resolved")
    _commit_play_step(
        engine, spec, ok=True, chooser=chooser, receipt=receipt,
        command_id=command_id, digest=digest, result=result,
    )


def _open_decision(engine: Engine, spec: dict) -> dict:
    """The pending decision this answer names.

    A ticket from an earlier decision is rejected. Replay keeps that rejection
    instead of applying the answer to whichever decision is open now.
    """
    pending = engine.campaign.procedure_state.get("pending") if isinstance(
        engine.campaign.procedure_state, dict) else None
    if not isinstance(pending, dict):
        raise EngineError("That decision is no longer open")
    named = spec.get("decision") if isinstance(spec, dict) else None
    if named is not None and named != pending.get("decision"):
        raise EngineError("That decision is no longer open")
    return pending


def _execute_action_body(spec: dict, engine: Engine) -> dict:
    """Dispatch one action spec. Raises EngineError on rejection."""
    from .dicebound_play import dispatch
    routed = dispatch(spec, engine)
    if routed is not None:
        return routed
    t = spec.get("type")
    if t == "kernel_action":
        return {"ok": True, **engine.kernel_action(
            spec.get("actor", "pc"), spec.get("action"), target=spec.get("target"),
            command_id=spec.get("command_id"), text=spec.get("text"),
        )}
    if t == "procedure_answer":
        from .procedure_play import answer
        pending = _open_decision(engine, spec)
        return {"ok": True, **answer(
            engine, pending.get("decision"), spec.get("value"),
            command_id=spec.get("command_id"), record=False,
            actor=spec.get("actor"),
        )}
    if t == "procedure_cancel":
        from .procedure_play import cancel
        pending = _open_decision(engine, spec)
        return {"ok": True, **cancel(
            engine, pending.get("decision"),
            command_id=spec.get("command_id"), record=False,
        )}
    if t == "advance_turn":
        from .procedure_play import _apply_turn
        return {"ok": True, **_apply_turn(engine, command_id=spec.get("command_id"))}
    if t == "roll":
        r = engine.roll(spec.get("formula", "1d20"), actor=spec.get("actor", "gm"),
                        purpose=spec.get("purpose"))
        return {"ok": True, "kind": "roll", "formula": r.formula, "total": r.total,
                "dice": r.dice}
    if t == "system_check":
        o = engine.system_check(
            spec["actor"], spec["ability"],
            difficulty=spec.get("difficulty"),
            dc=spec.get("dc"),
            bonus=int(spec.get("bonus") or 0),
            penalty=int(spec.get("penalty") or 0),
            spend=int(spec.get("spend") or 0),
            invokes=int(spec.get("invokes") or 0),
            pool=spec.get("pool"),
            position=str(spec.get("position") or "risky"),
            effect=str(spec.get("effect") or "standard"),
            focus=bool(spec.get("focus")),
            footing_changed=bool(spec.get("footing_changed")),
            target_rank=spec.get("target_rank"),
            purpose=spec.get("purpose"),
            versus=spec.get("versus"),
            aspect=spec.get("aspect"),
        )
        out = o.to_dict()
        out["ability"] = spec["ability"]
        recorded = engine._results[-1]["result"] if engine._results else {}
        if isinstance(recorded, dict):
            for key in ("opposed", "winner", "degree", "opposition",
                        "opposition_roll", "opposition_value"):
                if key in recorded:
                    out[key] = recorded[key]
        engine._direct_native = o
        return {"ok": True, "kind": "check", "result": out}
    if t == "check":
        engine.prepare_seated_check(
            spec["actor"], spec["ability"], aspect=spec.get("aspect"),
        )
        paid = engine.pay_seated_check_costs(spec["actor"], spec)
        try:
            o = engine.system_check(
                spec["actor"], spec["ability"],
                difficulty=spec.get("difficulty"),
                dc=spec.get("dc"),
                bonus=int(spec.get("bonus") or 0),
                penalty=int(spec.get("penalty") or 0),
                spend=int(spec.get("spend") or 0),
                invokes=int(spec.get("invokes") or 0),
                pool=spec.get("pool"),
                position=str(spec.get("position") or "risky"),
                effect=str(spec.get("effect") or "standard"),
                focus=bool(spec.get("focus")),
                footing_changed=bool(spec.get("footing_changed")),
                target_rank=spec.get("target_rank"),
                purpose=spec.get("purpose"),
                aspect=spec.get("aspect"),
            )
        except Exception:
            engine._refund_check_costs(paid)
            raise
        out = o.to_dict()
        out["ability"] = spec["ability"]  # the skill/characteristic rolled, for the readout
        recorded = engine._results[-1]["result"] if engine._results else {}
        if isinstance(recorded, dict):
            for key in ("opposed", "winner", "degree", "opposition",
                        "opposition_roll", "opposition_value"):
                if key in recorded:
                    out[key] = recorded[key]
        return {"ok": True, "kind": "check", "result": out}
    if t == "opposed":
        engine.prepare_seated_check(
            spec["actor"], spec["ability"], versus=spec.get("target"),
        )
        paid = engine.pay_seated_check_costs(spec["actor"], spec)
        try:
            o = engine.opposed_check(
                spec["actor"], spec.get("target"), spec["ability"],
                bonus=int(spec.get("bonus") or 0),
                penalty=int(spec.get("penalty") or 0),
                purpose=spec.get("purpose"),
            )
        except Exception:
            engine._refund_check_costs(paid)
            raise
        out = o.to_dict()
        out["ability"] = spec["ability"]
        recorded = engine._results[-1]["result"] if engine._results else {}
        if isinstance(recorded, dict):
            for key in ("opposed", "winner", "degree", "opposition",
                        "opposition_roll", "opposition_value", "success", "level"):
                if key in recorded:
                    out[key] = recorded[key]
        return {"ok": True, "kind": "opposed", "result": out}
    if t == "attack":
        o = engine.attack(spec["actor"], spec["target"],
                          damage_formula=spec.get("damage"), purpose=spec.get("purpose"))
        engine._direct_native = o
        return {"ok": True, "kind": "attack", "result": o.to_dict()}
    if t == "defence":
        result = engine.defence(
            spec["actor"], spec.get("target"), spec["ability"],
            mode=str(spec.get("mode") or "dodge"),
            bonus=int(spec.get("bonus") or 0),
            penalty=int(spec.get("penalty") or 0),
            purpose=spec.get("purpose"),
        )
        return {"ok": True, "kind": "defence", "result": result}
    if t in ("damage_bonus", "insanity", "skill_tick", "chase",
             "stress", "absorb", "consequence", "concede", "taken_out", "aspects"):
        result = engine.seated_protocol(t, spec.get("actor", "pc"), spec)
        return {"ok": True, "kind": t, "result": result}
    if t == "damage":
        new = engine.apply_damage(spec["target"], int(spec["amount"]), source=spec.get("source"))
        engine._direct_native = new
        return {"ok": True, "kind": "damage", "new_hp": new}
    if t == "heal":
        new = engine.heal(spec["target"], int(spec["amount"]), source=spec.get("source"))
        return {"ok": True, "kind": "heal", "new_hp": new}
    if t == "roll_round":  # dicebound: roll the actor's dice into a fresh pool
        actor = spec.get("actor", "pc")
        # Preamble rolls that only open a pool for look/spend pass tick_clock=False
        # so they do not start the slipway dock clock; the Roll button leaves it True.
        tick_clock = spec.get("tick_clock", True)
        if tick_clock is not True and tick_clock is not False:
            tick_clock = True
        pool = engine.roll_round(actor, purpose=spec.get("purpose"),
                                 tick_clock=bool(tick_clock))
        # The pool is what the engine returns; the per-die faces live in the
        # roll_round result it just recorded. A later result (the place's Sanity
        # toll) must not hide those faces or the clock line.
        rolled = next((r for r in reversed(engine._results)
                       if r.get("kind") == "roll_round"), {})
        out = {"ok": True, "kind": "roll_round", "actor": actor,
               "pool": pool, "shown": rolled.get("shown") or [],
               "clock": rolled.get("clock") or ""}
        if rolled.get("combat_round"):
            out["combat_round"] = rolled["combat_round"]
        if rolled.get("pending_attack"):
            out["pending_attack"] = rolled["pending_attack"]
        if rolled.get("pending_attack_queue"):
            out["pending_attack_queue"] = rolled["pending_attack_queue"]
        if rolled.get("enemy_skips"):
            out["enemy_skips"] = rolled["enemy_skips"]
        if engine._results and engine._results[-1].get("kind") == "sanity":
            toll = engine._results[-1]
            out["sanity_from"] = toll.get("from")
            out["sanity_to"] = toll.get("to")
        return out
    if t == "use_ability":  # dicebound: play a card by spending its dice-cost
        # Flattened (not nested under "result"): the engine's payload already carries
        # "kind": "use_ability", and a phone UI wants the gate/effect at the top level.
        r = engine.use_ability(spec["actor"], spec["item"], spec["ability"],
                               target=spec.get("target"), purpose=spec.get("purpose"),
                               spend=spec.get("spend"))
        return {"ok": True, **r}
    if t == "equip":  # dicebound: ready an item into one of two hands (D-019)
        r = engine.equip(spec.get("actor", "pc"), spec["item"], replace=spec.get("replace"))
        return {"ok": True, **r}
    if t == "unequip":  # dicebound: stow a hand item back into the pack
        r = engine.unequip(spec.get("actor", "pc"), spec["item"])
        return {"ok": True, **r}
    if t == "extinguish":  # put a light source out (D-018)
        r = engine.extinguish(spec.get("actor", "pc"), spec.get("item", ""))
        return {"ok": True, **r}
    if t == "relight":  # light a source again
        r = engine.relight(spec.get("actor", "pc"), spec.get("item", ""))
        return {"ok": True, **r}
    if t == "strike":  # dicebound: a bare-fisted attack, 1 Brawn or 1 Finesse
        r = engine.strike(spec.get("actor", "pc"), spec["target"],
                          attribute=spec.get("attribute"), purpose=spec.get("purpose"))
        return {"ok": True, **r}
    if t == "improvise":  # dicebound: grab a room object and use it this round
        r = engine.improvise(spec.get("actor", "pc"), spec["item"],
                             ability=spec.get("ability"), target=spec.get("target"),
                             purpose=spec.get("purpose"), spend=spec.get("spend"))
        return {"ok": True, **r}
    if t == "depart":  # the captain takes the player off, because the talk earned it
        r = engine.depart(spec.get("actor", "pc"))
        return {"ok": True, **r}
    if t == "remain":  # the player stays; the captain casts off and the threat wakes
        r = engine.remain(spec.get("actor", "pc"))
        return {"ok": True, **r}
    if t == "glance":  # look around: no roll, only what is lying in the open
        r = engine.glance(spec.get("actor", "pc"))
        return {"ok": True, **r}
    if t == "look":  # spend Vision to notice what the fog is hiding
        r = engine.look(spec.get("actor", "pc"))
        return {"ok": True, **r}
    if t == "study":  # spend Vision to read a mark the glance does not show
        r = engine.study_mark(spec.get("actor", "pc"), spec.get("feature", "barrel"))
        return {"ok": True, **r}
    if t == "recall":  # spend Insight, once the mark is seen, to write the journal clue
        r = engine.recall_mark(spec.get("actor", "pc"), spec.get("feature", "barrel"))
        return {"ok": True, **r}
    if t == "examine":  # one place the player can already see; no second Vision roll
        r = engine.examine(spec.get("actor", "pc"), spec.get("feature", ""))
        return {"ok": True, **r}
    if t == "read":  # a page in the pack, in hand, or already revealed; no roll unless it has one
        r = engine.read(spec.get("actor", "pc"), spec.get("item", ""))
        return {"ok": True, **r}
    if t == "talk":  # speak with the captain before the dock turns hostile
        r = engine.talk(spec.get("actor", "pc"), spec.get("topic", "ask"),
                        ability=spec.get("ability"))
        if len(engine._results) >= 2 and engine._results[-2].get("kind") == "sanity":
            toll = engine._results[-2]
            r = {**r, "sanity_from": toll.get("from"), "sanity_to": toll.get("to")}
        return {"ok": True, **r}
    if t == "take":  # pick up an object lying in the current location
        card = engine.take(spec.get("actor", "pc"), spec.get("item", ""))
        world = engine._world_item(card.get("id") or "")
        found = str((world.data.get("found") if world is not None else "") or "").strip()
        return {"ok": True, "kind": "take", "actor": spec.get("actor", "pc"),
                "item": card.get("id"), "name": card.get("name"), "found": found}
    if t == "set_dice":
        forged = engine.set_dice(spec.get("actor", "pc"), spec.get("dice") or [])
        return {"ok": True, "kind": "dice_forged", **forged}
    if t == "choose_character":
        chosen = engine.choose_character(spec.get("actor", "pc"), spec.get("mode", ""),
                                         spec.get("premade", ""), spec.get("sheet"))
        return {"ok": True, "kind": "character_chosen", **chosen}
    if t == "accept_dice":
        kept = engine.accept_dice(spec.get("actor", "pc"))
        return {"ok": True, "kind": "dice_kept", **kept}
    if t == "set_vitals":  # dicebound: the 25-point HP/Sanity split (D-020)
        chosen = engine.set_vitals(spec.get("actor", "pc"),
                                   spec.get("hp"), spec.get("sanity"))
        return {"ok": True, "kind": "vitals_chosen", **chosen}
    if t == "level_up":  # spend the 5 points a new level grants
        gained = engine.level_up(spec.get("actor", "pc"),
                                 spec.get("hp_points", 0), spec.get("sanity_points", 0))
        return {"ok": True, "kind": "level_up", **gained}
    if t == "spend_face":  # dicebound: spend an unspent face-point on a die face
        spent = engine.spend_face_point(
            spec.get("actor", "pc"),
            spec.get("die", 0),
            int(spec.get("face", 0)),
            str(spec.get("attribute") or ""),
        )
        return {"ok": True, **spent}
    if t == "quilp_bargain":  # trade the red-seal scrap for the third die
        dealt = engine.complete_quilp_bargain(spec.get("actor", "pc"))
        return {"ok": True, **dealt}
    if t == "react":  # dicebound: spend a reaction die against the pending attack
        pending = engine.react(spec.get("actor", "pc"), spec.get("reaction", ""))
        engine._direct_native = pending
        counter = pending.get("last_counter") if isinstance(pending, dict) else None
        out = {"ok": True, "kind": "react", "reaction": spec.get("reaction"),
               "pending_attack": pending, "counter": counter}
        if isinstance(pending, dict) and pending.get("resolved"):
            # D-038: a failed counter lands its blow in the same call. The blow's
            # resolution (hit, damage, next_pending) rides along as an enemy_attack.
            out["resolved"] = True
            out["pending_attack"] = None
            out["resolution"] = {"kind": "enemy_attack", **pending}
        return out
    if t == "resolve":  # dicebound: commit the pending enemy attack
        r = engine.resolve_pending(spec.get("actor", "pc"))
        return {"ok": True, "kind": "enemy_attack", **r}
    if t == "transfer":
        ok = engine.transfer_item(spec["from"], spec["to"], spec["item"])
        return {"ok": ok, "kind": "transfer", "from": spec["from"], "to": spec["to"], "item": spec["item"]}
    if t == "objective":
        engine.set_objective(spec["name"], spec.get("status", "in_progress"),
                             **{k: v for k, v in spec.items() if k not in ("type", "name", "status")})
        return {"ok": True, "kind": "objective", "name": spec["name"]}
    if t == "move":
        before = engine.campaign.current_location
        actor = spec.get("actor", "pc")
        from .procedure_play import travel_action
        way = travel_action(engine, actor, spec["location"])
        if way:
            # The book authored this way, with its own cost and conditions.
            return {"ok": True, **engine.kernel_action(
                actor, way, command_id=spec.get("command_id"))}
        who = engine.campaign.entity(actor)
        known_before = {
            str(p) for p in ((who.data.get("known_places") if who is not None else None) or [])
            if str(p).strip()
        }
        # Resolve the id before walking so a revisit can skip the travel brochure.
        dest_ent = engine._location_entity(spec["location"])
        first_visit = bool(
            dest_ent is not None and dest_ent.id not in known_before
        )
        dest = engine.set_location(spec["location"])
        place = engine.campaign.entities.get(dest)
        desc = ""
        if first_visit and place is not None:
            desc = str((place.data.get("description") or "")).strip()
        woke = engine.wake_encounter_here(actor)
        stayed = dest == before
        return {"ok": True, "kind": "move", "location": dest,
                "name": place.name if place is not None else dest,
                "description": "" if stayed else desc, "woke": "" if stayed else woke,
                "stayed": stayed, "first_visit": bool(first_visit and not stayed)}
    if t == "force_exit":
        r = engine.force_exit(
            spec.get("actor", "pc"),
            spec["location"],
            spend=spec.get("spend"),
        )
        return {"ok": True, **r}
    if t == "condition":
        if spec.get("add"):
            engine.add_condition(spec["target"], spec["add"])
        elif spec.get("remove"):
            engine.clear_condition(spec["target"], spec["remove"])
        return {"ok": True, "kind": "condition"}
    if t == "fact":
        engine.record_fact(spec.get("kind", "world"), spec["text"], spec.get("known_by"))
        return {"ok": True, "kind": "fact"}
    quorum_ids = engine.quorum_move_ids() if engine.supports_quorum else QUORUM_MOVES
    if t in quorum_ids:
        actor = spec.get("actor", "pc")
        r = engine.quorum_move(actor, t, **{
            k: v for k, v in spec.items() if k not in ("type", "actor", "command_id")
        })
        engine._direct_native = r
        return {"ok": True, **r}
    raise EngineError(f"Unknown action type: {t!r}")


# --------------------------------------------------------------------------- #
# Human-GM input parsing: @-commands + free narration
# --------------------------------------------------------------------------- #
_CMD_RE = re.compile(r"^@(\w+)\s*(.*)$")


def parse_human_commands(text: str, *, moves=None, ops=None) -> tuple[str, list[dict]]:
    """Parse a human-GM line into (narration, action specs).

    Lines starting with @ are engine actions; everything else is free narration
    the human GM is reading aloud. This is the typed stand-in for the commit
    button + the DM reading their text aloud.
    """
    actions: list[dict] = []
    narration_lines: list[str] = []
    known = set(moves) if moves is not None else set(QUORUM_MOVES)
    bindings = ops or {}
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        m = _CMD_RE.match(line)
        if not m:
            narration_lines.append(line)
            continue
        name, rest = m.group(1), m.group(2).strip()
        if name in known:
            actions.append(_parse_quorum_command(name, rest, op=bindings.get(name)))
            continue
        spec = {"type": name}
        if rest:
            # simple "key=value key=value" args, plus a few positional conveniences
            for tok in rest.replace("=", " ").split():
                if re.match(r"^-?\d+(?:\.\d+)?$", tok):
                    spec["_pos"] = spec.get("_pos", []) + [tok]
                else:
                    spec.setdefault("_words", []).append(tok)
        actions.append(_normalize_command(name, spec))
    return "\n".join(narration_lines), actions


def _parse_quorum_command(move: str, rest: str, op: str | None = None) -> dict:
    """Insert takes cites (or 'gap') then text; challenge/cite/revise name a warrant first."""
    spec = {"type": move}
    parts = rest.split(maxsplit=1)
    if not parts:
        return spec
    subject = parts[0]
    detail = parts[1] if len(parts) == 2 else ""
    shape = op or {
        "propose": "insert_warrant",
        "challenge": "open_challenge",
        "cite": "add_cites",
        "revise": "amend_warrant",
    }.get(move)
    if shape == "insert_warrant":
        spec["text"] = detail
        if subject.lower() == "gap":
            spec["gap"] = True
        else:
            spec["cites"] = subject
    elif shape in ("open_challenge", "add_cites", "amend_warrant"):
        spec["warrant"] = subject
        if shape == "add_cites":
            spec["cites"] = detail
        elif shape == "amend_warrant":
            if detail == "--strike":
                spec["strike"] = True
            else:
                spec["text"] = detail
    return spec


def _normalize_command(name: str, spec: dict) -> dict:
    """Turn a parsed @command into an action spec the interpreter understands."""
    words = spec.get("_words", [])
    nums = [float(x) for x in spec.get("_pos", [])]
    ints = [int(x) for x in nums]
    if name == "kernel_action":
        # @kernel_action <action-id> [target-id]; Session binds the seated actor.
        return {"type": name, "action": words[0] if words else "",
                "target": " ".join(words[1:]) or None}
    if name == "roll":
        # join the word + number tokens into a single formula, e.g. "1d20+3"
        parts = words + [f"{int(n)}" if isinstance(n, float) and n.is_integer() else str(n)
                         for n in nums]
        formula = " ".join(parts) or "1d20"
        return {"type": "roll", "formula": formula}
    if name == "check":
        # @check <actor> <ability> <dc>
        actor = words[0] if len(words) >= 1 else "pc"
        ability = words[1] if len(words) >= 2 else "WIS"
        dc = ints[0] if ints else 15
        return {"type": "check", "actor": actor, "ability": ability, "dc": dc}
    if name == "attack":
        return {"type": "attack", "actor": words[0] if words else "pc",
                "target": words[1] if len(words) >= 2 else "enemy"}
    if name in ("damage", "heal"):
        return {"type": name, "target": words[0] if words else "enemy",
                "amount": ints[0] if ints else 0}
    if name == "transfer":
        # @transfer <from> <to> <item...>
        frm = words[0] if len(words) >= 1 else "pc"
        to = words[1] if len(words) >= 2 else "npc"
        item = " ".join(words[2:]) if len(words) >= 3 else (ints[0] if ints else "")
        return {"type": "transfer", "from": frm, "to": to, "item": str(item)}
    if name == "objective":
        status = "complete" if words and words[0] in ("done", "complete", "closed") else "in_progress"
        name2 = " ".join(words[1:]) if status == "complete" else " ".join(words)
        return {"type": "objective", "name": name2 or "objective", "status": status}
    if name == "move":
        return {"type": "move", "location": " ".join(words) or "somewhere"}
    if name == "round":  # dicebound: roll the actor's dice (default the single PC)
        return {"type": "roll_round", "actor": words[0] if words else "pc"}
    if name == "use":  # dicebound: @use <item> <ability> [target]
        item = words[0] if words else ""
        ability = words[1] if len(words) >= 2 else ""
        target = " ".join(words[2:]) if len(words) >= 3 else None
        return {"type": "use_ability", "actor": "pc", "item": item, "ability": ability, "target": target}
    if name == "take":  # dicebound: @take <item>
        return {"type": "take", "actor": "pc", "item": " ".join(words)}
    if name == "read":  # @read <item>
        return {"type": "read", "actor": "pc", "item": " ".join(words)}
    if name == "react":  # dicebound: @react <reaction>  (block / dodge / cover)
        return {"type": "react", "actor": "pc", "reaction": words[0] if words else ""}
    if name == "resolve":  # dicebound: commit the pending enemy attack
        return {"type": "resolve", "actor": "pc"}
    return {"type": name}


# --------------------------------------------------------------------------- #
# The session
# --------------------------------------------------------------------------- #
class Session:
    def __init__(self, scenario: Scenario, engine: Engine, *, provider: Provider | None = None,
                 manual: bool = False, out=None, gm: "GM | None" = None,
                 presence=None, connection_id: str = "cli") -> None:
        self.scenario = scenario
        self.engine = engine
        self.manual = manual
        self.out = out or (lambda *a, **k: None)
        self.provider = provider
        self.gm = gm
        self.presence = presence
        self.connection_id = connection_id
        self.turns: list[TurnResult] = []
        if presence is not None:
            from .session_host import bind_engine_session
            bind_engine_session(engine, presence, connection_id, role="gm")
        if not manual and provider is not None and gm is None:
            self.gm = GM(scenario, engine, provider)

    # -- opening --
    def intro(self) -> str:
        """The opening narration a participant reads aloud."""
        return (self.scenario.setup or f"{self.scenario.title}. The group gathers. "
                f"You are at {self.scenario.starting_location}. What do you do?").strip()

    def _keep_asked_handling(self, text: str, actions: list, named: "str | None") -> list:
        """Drop a take or an examine the player did not ask for.

        The model narrates freely. Picking something up, or opening a place, is
        the player's action. A line that only talks does not empty the dock.
        """
        take_asked = player_wants_to_take(text)
        takes = [a for a in actions if a.get("type") == "take"]
        keep_takes: list = []
        if take_asked and takes:
            named_takes = []
            for a in takes:
                world = self.engine._world_item(str(a.get("item") or ""))
                label = world.name if world is not None else str(a.get("item") or "")
                if text_names_item(text, str(a.get("item") or ""), label):
                    named_takes.append(a)
            keep_takes = named_takes or takes
        kept = []
        for a in actions:
            if a.get("type") == "take":
                continue
            if a.get("type") == "examine":
                feature = str(a.get("feature") or "")
                record = _feature_record(self.engine, feature)
                if feature and _asked_to_inspect(text, feature, str(record.get("name") or "")):
                    kept.append(a)
                continue
            if a.get("type") == "read":
                item = str(a.get("item") or "")
                world = self.engine._world_item(item)
                label = world.name if world is not None else item
                if item and _player_wants_to_read(text) and text_names_item(text, item, label):
                    kept.append(a)
                continue
            kept.append(a)
        return kept + keep_takes

    def _needs_round_roll(self, actor: str) -> bool:
        """Whether ``actor`` has not rolled this round and a roll is lawful.

        A pending attack bars a fresh roll (the player defends with what is left
        of the pool), and a live pool means the round has already been paid for.
        The per-round pool is a *dicebound* economy: a diceless actor (a CoC
        investigator, who has no dice) never rolls a round — its actions cost
        nothing, and a roll would be a spurious empty event the AI GM would
        otherwise inject before every cost-free play.
        """
        ent = self.engine.campaign.entity(actor)
        if ent is None or not ent.alive():
            return False
        if ent.data.get("pending_attack"):
            return False
        if not ent.data.get("dice"):
            return False
        return not ent.data.get("pool")

    def _actor_can_look(self, actor: str) -> bool:
        """Whether ``actor`` can spend a Vision die to look.

        'look' is a dicebound economy: it spends a Vision die from the per-round
        pool. A diceless actor (a CoC investigator, who has no dice) has no pool,
        so 'look around' is the Keeper's narration or a Skill check — never a Vision
        roll the engine would reject as 'missing Vision'.
        """
        ent = self.engine.campaign.entity(actor)
        return bool(ent and (ent.data.get("dice") or ent.data.get("pool")))

    # -- one turn --
    def turn(self, player_text: str, *, log_player: bool = True,
             actor: str | None = None, commands: bool = True) -> TurnResult:
        """Process one player utterance. In manual mode the human types @commands;
        in AI mode the GM interprets intent and proposes actions. ``commands``
        is false for a player's line at a human-GM table: its ``@`` lines are talk.

        Atomicity is **per action**, not per turn: each action either applies or
        lands in ``rejections`` with the world unchanged for that action. If the
        model proposes several actions and action N fails, actions 1..N−1 stay
        committed. Callers that need all-or-nothing must snapshot before ``turn``.
        """
        who = _party_actor(self.engine, actor) or "pc"
        actions: list[dict] = []
        narration = ""

        if self.presence is not None:
            held = self.presence.gate(self.connection_id)
            if not held.get("ok"):
                tr = TurnResult(
                    player_text=player_text,
                    narration="",
                    actions=[],
                    results=[],
                    rejections=[{
                        "action": {"type": "turn"},
                        "reason": str(held.get("message") or held.get("code") or "NO_SESSION"),
                        "code": str(held.get("code") or "NO_SESSION"),
                    }],
                )
                self.turns.append(tr)
                return tr

        if self.manual and not commands:
            narration = player_text
        elif self.manual:
            narration, actions = parse_human_commands(
                player_text,
                moves=self.engine.quorum_move_ids() if self.engine.supports_quorum else None,
                ops=self.engine.quorum_move_ops() if self.engine.supports_quorum else None,
            )
        else:
            assert self.gm is not None, "AI mode needs a GM/provider"
            resp = self.gm.turn(player_text, log_player=log_player, phase="decide")
            if getattr(resp, "error", None):
                tr = TurnResult(
                    player_text=player_text,
                    narration="",
                    actions=[],
                    results=[],
                    rejections=[{
                        "action": {"type": "provider"},
                        "reason": str(resp.error),
                    }],
                )
                self.turns.append(tr)
                return tr
            narration = resp.narration
            actions = gate_actions(list(resp.actions))

        # Multi-seat tables: rewrite bare / legacy ``pc`` actors onto the seated PC.
        for a in actions:
            if not isinstance(a, dict):
                continue
            raw = a.get("actor")
            if raw in (None, "", "pc") and who != "pc":
                a["actor"] = who

        # Quorum: inject protocol moves from clear player verbs when the small
        # decider returned nothing (or forgot propose/seal/pass). A human-GM
        # table still plays a named Frame line; ordinary talk stays narration.
        if self.engine.supports_quorum:
            from .quorum_intent import (
                quorum_actions_from_text,
                quorum_insert_needs_text,
            )
            pinned = set(self.engine.quorum_move_ids())
            if not any(a.get("type") in pinned for a in actions):
                injected_q = quorum_actions_from_text(player_text, self.engine, who)
                if injected_q:
                    actions = list(actions) + injected_q
                    if self.manual and (narration or "").strip() == (player_text or "").strip():
                        narration = ""
                elif quorum_insert_needs_text(player_text, self.engine):
                    actions = list(actions) + [{
                        "type": next(
                            move for move, op in self.engine.quorum_move_ops().items()
                            if op == "insert_warrant"
                        ),
                        "actor": who,
                        "text": "",
                    }]
                    if self.manual and (narration or "").strip() == (player_text or "").strip():
                        narration = ""

        # Looking is an engine roll, not a sentence the model may invent. If the
        # player tried to see and the model forgot the action, roll anyway.
        injected_look = False
        named = _place_already_seen(self.engine, player_text, who)
        wants_glance = (not self.manual and player_wants_to_glance(player_text)
                        and not player_wants_to_search(player_text))
        if wants_glance:
            # "Look around" notices what is lying in the open. Naming the skiff
            # they stepped out of does not turn it into an examination, and a
            # model look does not spend Vision for a glance.
            actions = [a for a in actions if a.get("type") not in ("look", "examine", "glance")]
            actions.append({"type": "glance", "actor": who})
        elif named and not self.manual and _asked_to_inspect(
                player_text, named, str(_feature_record(self.engine, named).get("name") or "")):
            # Opening or studying one place they can see is the examine, even
            # when the model only narrated it.
            actions = [a for a in actions if a.get("type") not in ("look", "examine")]
            actions.append({"type": "examine", "actor": who, "feature": named})
        elif (not self.manual and player_wants_to_look(player_text)
                and _knife_approach(player_text) is None
                and not any(a.get("type") == "look" for a in actions)
                and self._actor_can_look(who)):
            actions.append({"type": "look", "actor": who})
            injected_look = True

        # A model that loots while the player was only talking does not get to
        # empty the room. Take and examine land when the player's own words ask.
        if not self.manual:
            actions = self._keep_asked_handling(player_text, actions, named)
        if not self.manual and _addresses_npc(self.engine, player_text):
            # Speaking to someone is not a search: no Vision spend, no pool roll.
            actions = [a for a in actions if a.get("type") != "look"]
            injected_look = False
        if not self.manual and _mentions_knife(player_text):
            # The words choose the act. A model that names the other stat, or
            # sails away, does not get to decide. Asking him is not a search:
            # a look would open a pool roll; keep the knife talk clean.
            approach = _knife_approach(player_text)
            drop = {"depart", "remain", "take"}
            if approach:
                drop |= {"look", "roll_round"}
            actions = [a for a in actions
                       if a.get("type") not in drop
                       and not (a.get("type") == "talk" and a.get("topic") == "knife")]
            spec = {"type": "talk", "actor": who, "topic": "knife"}
            if approach:
                spec["ability"] = approach
            actions.append(spec)
        elif (not self.manual and _player_asks_captain_lore(self.engine, player_text, who)
                and not any(a.get("type") == "talk" for a in actions)):
            # Lore questions use his authored ask line. Free narration invents
            # bell/abbey lore he does not know. Social address does not.
            busy = {"look", "glance", "examine", "read", "take", "depart", "remain",
                    "use_ability", "strike", "improvise"}
            if not any(a.get("type") in busy for a in actions):
                actions = [a for a in actions if a.get("type") != "move"]
                actions.append({"type": "talk", "actor": who, "topic": "ask"})
        if (not self.manual and player_wants_to_take(player_text)
                and not any(a.get("type") == "take" for a in actions)
                and not any(a.get("type") == "talk" and a.get("topic") == "knife"
                            for a in actions)):
            item = _revealed_item_named(self.engine, player_text)
            if item:
                actions.append({"type": "take", "actor": who, "item": item})
        if not self.manual and not any(a.get("type") in ("extinguish", "relight") for a in actions):
            flame = _light_change_asked(self.engine, player_text, who)
            if flame:
                actions.append({"type": flame[0], "actor": who, "item": flame[1]})
        if not self.manual:
            actions = _drop_unasked_departure(player_text, actions)
            # Journal section names and other invented verbs never reach the engine.
            pinned = set(self.engine.quorum_move_ids()) if self.engine.supports_quorum else set()
            actions = [a for a in actions
                       if isinstance(a.get("type"), str)
                       and (a.get("type") in KNOWN_ACTION_TYPES or a.get("type") in pinned)]
            actions = _drop_placeholder_actions(actions)

        # Movement is an engine event: the model must emit a `move`, but a small
        # model narrates a crossing without emitting it. When the player's words
        # name one reachable exit and the model offered no move, inject it so the
        # world cannot be stalled by a silent narration. The engine stays the source
        # of truth — an unreachable destination is rejected by set_location, never
        # forced, and the move is prepended so the player arrives before any other
        # action the model proposed this turn.
        injected_move = False
        if (not self.manual and not any(a.get("type") == "move" for a in actions)
                and player_wants_to_move(player_text)):
            dest = _exit_named(self.engine, player_text)
            if dest and dest != self.engine.campaign.current_location:
                actions = [{"type": "move", "actor": who, "location": dest}] + actions
                injected_move = True
        # A line that only looks, reads or talks walks nobody out of the place.
        # What the model told of that walk was a guess, so it is told again.
        if (not self.manual and player_stays_put(player_text)
                and any(a.get("type") in ("move", "force_exit") for a in actions)):
            actions = [a for a in actions if a.get("type") not in ("move", "force_exit")]
            injected_move = True

        # Reading a page is speech, not a search of the fog and not a round roll.
        # The skiff leaves on the third counted roll; opening a letter must not.
        if not self.manual:
            docs = _documents_named(self.engine, player_text)
            if docs:
                actions = [a for a in actions
                           if a.get("type") not in ("look", "glance", "read")]
                place_id = named if named and _asked_to_inspect(
                    player_text, named,
                    str(_feature_record(self.engine, named).get("name") or "")) else ""
                if not place_id:
                    actions = [a for a in actions if a.get("type") != "examine"]
                spending = {"look", "use_ability", "react", "strike", "improvise"}
                if not any(a.get("type") in spending for a in actions):
                    actions = [a for a in actions if a.get("type") != "roll_round"]
                # Study / use_ability already opens the page; do not also inject
                # read for the same document (that burns a narrate follow-up).
                have = {str(a.get("item") or "") for a in actions
                        if a.get("type") in ("read", "use_ability")}
                for doc in docs:
                    if doc not in have:
                        actions.append({"type": "read", "actor": who, "item": doc})

        # dicebound: the pool is rolled per round, not assumed. The state tells the
        # GM "(empty — roll_round first)" and a small local model still spends a
        # pool that was never rolled, so the session guarantees the preamble: if a
        # proposed action spends the pool and the actor has not rolled this round,
        # roll first. The roll is an ordinary engine event (recorded, shown). It
        # never *re-rolls* an existing pool — "cannot afford" is a game state, not
        # a bookkeeping failure.
        if not self.manual and not any(a.get("type") == "roll_round" for a in actions):
            spending = {a.get("actor", who) for a in actions
                        if a.get("type") in ("look", "study", "recall", "use_ability",
                                             "react", "strike", "improvise")}
            # tick_clock=False: opening a pool for look/spend is not a player Round
            # on the dock clock. Only /api/round (and combat) count those beats.
            rolls = [{"type": "roll_round", "actor": actor_id,
                      "purpose": "the round this action belongs to",
                      "tick_clock": False}
                     for actor_id in sorted(spending) if self._needs_round_roll(actor_id)]
            if rolls:
                actions = rolls + actions

        results: list[dict] = []
        rejections: list[dict] = []
        ordered = self.engine.order_quorum_actions(actions)
        remaining = self._run_turn_actions(ordered, results, rejections)
        if remaining is not None:
            tr = TurnResult(
                player_text=player_text, narration=narration, actions=actions,
                results=results, rejections=rejections, remaining=remaining,
                injected_look=injected_look, injected_move=injected_move, parked=True,
            )
            self.turns.append(tr)
            return tr
        return self._finish_turn_narration(
            player_text, narration, actions, results, rejections,
            injected_look=injected_look, injected_move=injected_move,
        )

    def _run_turn_actions(self, specs: list, results: list, rejections: list) -> list | None:
        """Run specs until one parks. Return the unrun tail, or None when all ran."""
        for index, spec in enumerate(specs):
            try:
                result = execute_action(spec, self.engine)
                results.append(result)
                for extra in self.engine._results:
                    if extra.get("kind") == "omen" and not extra.get("_shown"):
                        extra["_shown"] = True  # An omen is told with one line, not with each after it.
                        results.append(extra)
                if result.get("status") == "waiting_roll":
                    return list(specs[index + 1:])
            except EngineError as e:
                # Rejected action: the world is unchanged. Surface it for narration.
                rejections.append({"action": spec, "reason": str(e),
                                   "player": e.player_message})
            except (KeyError, DiceError, ValueError, TypeError) as e:
                # Bad amount/bonus (or other non-numeric LLM fields) must not
                # crash the turn — treat like a rejected action.
                rejections.append({"action": spec, "reason": f"bad action: {e}"})
        return None

    def continue_parked_turn(self, tr: TurnResult, finished: dict) -> TurnResult:
        """Replace the parked receipt with the finished draw, then run the rest."""
        results = list(tr.results)
        for index, result in enumerate(results):
            if isinstance(result, dict) and result.get("status") == "waiting_roll":
                results[index] = finished
                break
        rejections = list(tr.rejections)
        remaining = self._run_turn_actions(list(tr.remaining), results, rejections)
        if remaining is not None:
            parked = TurnResult(
                player_text=tr.player_text, narration=tr.narration, actions=tr.actions,
                results=results, rejections=rejections, remaining=remaining,
                injected_look=tr.injected_look, injected_move=tr.injected_move, parked=True,
            )
            if self.turns:
                self.turns[-1] = parked
            return parked
        finished_turn = self._finish_turn_narration(
            tr.player_text, tr.narration, tr.actions, results, rejections,
            injected_look=tr.injected_look, injected_move=tr.injected_move,
            replace_last=True,
        )
        return finished_turn

    def _finish_turn_narration(
        self, player_text: str, narration: str, actions: list, results: list,
        rejections: list, *, injected_look: bool, injected_move: bool,
        replace_last: bool = False,
    ) -> TurnResult:
        # A check or a look is unresolved fiction until the GM hears the result
        # and answers in character. One follow-up, so this cannot loop.
        looked = any(r.get("kind") == "look" for r in results)
        look_refused = any((rj.get("action") or {}).get("type") == "look"
                           for rj in rejections)
        # A state-changing action the model narrated in silence (a bare move, a bare
        # pickup) still needs a voice: the GM narrates the crossing the engine just
        # recorded. This is what turns a one-line JSON action into a scene.
        silent = any(r.get("ok") for r in results) and not (narration or "").strip()
        # A routed provider's decider writes no narration: the scene is spoken by the
        # narrator in the follow-up, so fire it for every routed turn, not only the
        # outcome-bearing ones. For a single model this stays False and the follow-up
        # fires only when there is an outcome to narrate, exactly as before.
        separate = getattr(self.provider, "needs_separate_narration", False)
        perform_talk = _talk_is_performed(results)
        if not self.manual and (
                separate
                or any(r.get("kind") in (
                    "check", "look", "examine", "read", "glance", "move", "omen", "clock")
                    for r in results)
                or perform_talk
                or any(r.get("kind") == "roll_round" and str(r.get("clock") or "").strip()
                       for r in results)
                or look_refused or silent or injected_move):
            from .gm import resolve_voice
            voice, _src = resolve_voice(self.scenario)
            follow = self.gm.turn(
                _consequence(results, rejections, voice=voice),
                log_player=False, phase="narrate")
            follow_text = "" if getattr(follow, "error", None) else (follow.narration or "")
            if looked:
                # The model's reply was a guess. Keep only the scene it set
                # before the action, then the line that follows the real roll.
                prefix = "" if injected_look else narration
                narration = "\n\n".join(p for p in (prefix, follow_text) if p).strip()
            elif injected_move or perform_talk:
                # Crossing or Mnestic talk: first-pass freestyle is a guess; keep
                # only the consequence line constrained by the engine / ceiling.
                narration = follow_text.strip()
            elif follow_text:
                narration = (narration + "\n\n" + follow_text).strip()
            if perform_talk and (narration or "").strip():
                narration = _ground_performed_talk(
                    self.engine.campaign, narration,
                    getattr(getattr(self.engine, "store", None), "mirror", None),
                )
            actions = actions + list(follow.actions)
            remaining = self._run_turn_actions(
                _drop_unasked_departure(
                    player_text,
                    [a for a in follow.actions if a.get("type") in ("depart", "remain")]),
                results, rejections,
            )
            if remaining is not None:
                parked = TurnResult(
                    player_text=player_text, narration=narration, actions=actions,
                    results=results, rejections=rejections, remaining=remaining,
                    injected_look=injected_look, injected_move=injected_move, parked=True,
                )
                if replace_last and self.turns:
                    self.turns[-1] = parked
                else:
                    self.turns.append(parked)
                return parked

        narration = _align_narration(narration, results)
        narration = _drop_scripted_frame_holding(narration, results)
        tr = TurnResult(player_text=player_text, narration=narration, actions=actions,
                        results=results, rejections=rejections)
        if replace_last and self.turns:
            self.turns[-1] = tr
        else:
            self.turns.append(tr)
        if self.presence is not None:
            from .session_host import publish_cli_campaign
            publish_cli_campaign(self.presence, self.engine)
        return tr

    def interactive(self, *, max_turns: int | None = None) -> None:
        """Interactive loop. Ctrl-D / 'end' stops."""
        self.out(self.intro())
        self.out("Type the player's words/actions. In manual mode, prefix engine "
                 "actions with @ (e.g. @attack ashward, @check pc WIS 15). "
                 "Type 'end' to stop, or 'save' to persist.")
        n = 0
        while True:
            try:
                line = input(">>> ").strip()
            except (EOFError, KeyboardInterrupt):
                break
            if not line:
                continue
            if line.lower() in ("end", "quit", "exit"):
                break
            if line.lower() == "save":
                self.engine.store.save(self.engine.campaign) if self.engine.store else None
                self.out(f"[saved campaign {self.engine.campaign.id}]")
                continue
            tr = self.turn(line)
            if tr.narration:
                self.out(tr.narration)
            for r in tr.rejections:
                self.out(f"[the engine rejected: {r['reason']}]")
            for r in tr.results:
                if r.get("ok") is not False:
                    self.out(f"[engine: {r}]")
            n += 1
            if max_turns and n >= max_turns:
                break
