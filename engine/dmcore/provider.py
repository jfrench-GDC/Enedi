"""LLM providers for the AI DM.

Three backends behind one interface, so the slice can run:

    ScriptedProvider          deterministic, offline — for tests and when no model
                              is reachable. The session *always* runs without a model.
    OllamaProvider            local, on a home computer/phone (decision D-005/D-007).
    OpenAICompatibleProvider  a *temporary* cloud fallback that decouples "is it
                              fun?" from "can the hardware run it?" (D-007).

The action protocol is **model-agnostic**: the model emits narration, and *if* it
wants the engine to do something, a fenced ```json ... ``` block with an "actions"
list. We parse that block and route every action through the engine. This works
with any model regardless of function-calling support — important for the thin
slice, where a specific local model's formatting can't be relied on.
"""
from __future__ import annotations

import json
import os
import re
import sys
import time
import urllib.request
from abc import ABC, abstractmethod
from dataclasses import dataclass, field


def _core():
    try:
        import enedi_core
    except ImportError:
        return None
    return enedi_core

# The fenced JSON action protocol. A model may append this block to its narration.
# Models also leak the block without fences, and some wrap a draft in <think>.
_FENCE_RE = re.compile(r"```(?:json)?\s*", re.IGNORECASE)
_THINK_PAIR_RE = re.compile(r"<think>.*?</think>", re.DOTALL | re.IGNORECASE)
_THINK_CLOSE_RE = re.compile(r"</think>", re.IGNORECASE)
_EMPH_RE = re.compile(r"\*+([^*]+)\*+")
_LOOK_INTENT_RE = re.compile(
    r"\b(look(?:ing|ed)?|peer(?:ing|ed)?|squint(?:ing|ed)?|scan(?:ning|ned)?|"
    r"gaze|gazing|gazed|stare|staring|stared|search(?:ing|ed)?)\b",
    re.IGNORECASE,
)
_GLANCE_INTENT_RE = re.compile(
    r"\b(look around|look about|glance(?:d|s|ing)?|see what)\b",
    re.IGNORECASE,
)
_SEARCH_INTENT_RE = re.compile(
    r"\b(search(?:ing|ed)?|harder|carefully|hidden|peer(?:ing|ed)?|"
    r"squint(?:ing|ed)?|into the fog|make out)\b",
    re.IGNORECASE,
)
_TAKE_INTENT_RE = re.compile(
    r"\b(take|takes|taking|took|grab(?:s|bing|bed)?|pick(?:\s+up)?|"
    r"pocket|snatch|seize)\b",
    re.IGNORECASE,
)
_MOVE_INTENT_RE = re.compile(
    r"\b(go(?:es|ing|t)?|move(?:s|d|ing)?|walk(?:s|ed|ing)?|head(?:s|ed|ing)?|"
    r"enter(?:s|ed|ing)?|approach(?:es|ed|ing)?|climb(?:s|ed|ing)?|"
    r"descend(?:s|ed|ing)?|return(?:s|ed|ing)?|come(?:s|ing)?|"
    r"step(?:s|ped|ping)?|cross(?:es|ed|ing)?|leave|venture(?:s|d|ing)?|"
    r"sneak(?:s|ed|ing)?|travel(?:s|ed|ing)?|journey(?:s|ed|ing)?|"
    r"proceed(?:s|ed|ing)?|advance(?:s|d|ing)?|upstairs|downstairs|"
    r"make my way|make for|go back|return to|back to|over to|toward|towards)\b",
    re.IGNORECASE,
)

# The action vocabulary the Keeper is taught to emit (session.execute_action).
# The bare-object fallback accepts only these "type" values, so prose that merely
# contains braces is never mistaken for an engine action.
KNOWN_ACTION_TYPES = frozenset({
    "roll", "check", "opposed", "attack", "defence", "damage_bonus", "insanity",
    "skill_tick", "chase", "stress", "absorb", "consequence", "concede", "taken_out",
    "aspects", "damage", "heal", "roll_round", "use_ability",
    "depart", "remain", "look", "glance", "study", "recall", "examine", "read", "talk", "take", "set_dice",
    "accept_dice", "react", "resolve", "transfer", "objective", "move", "force_exit",
    "condition", "fact", "spend_face", "quilp_bargain", "extinguish", "relight",
    "advance_turn",
    # Quorum protocol moves
    "propose", "challenge", "cite", "revise", "retrieve", "seal", "pass",
})
_MOVE_KEY = re.compile(r"^[a-z][a-z0-9_]{0,63}$")


def accepted_action_type(name) -> bool:
    """Shipped verbs, plus a key-shaped Frame id the session will keep or drop."""
    return isinstance(name, str) and (name in KNOWN_ACTION_TYPES or bool(_MOVE_KEY.fullmatch(name)))


@dataclass
class ProviderResponse:
    narration: str
    actions: list = field(default_factory=list)
    raw: str = ""
    error: str | None = None


class Provider(ABC):
    name = "base"

    @abstractmethod
    def chat(self, messages: list[dict], *, system: str | None = None,
             **kwargs) -> ProviderResponse:
        ...

    # -- shared: pull actions out of the model's text --
    @staticmethod
    def parse_actions(text: str) -> tuple[str, list]:
        """Split a model reply into (narration, actions).

        Narration is the prose *before* the first action block. Anything the model
        writes after the block is a guess at the outcome; the engine hasn't rolled yet.
        Thinking tags, fences, and bare ``{"actions": ...}`` objects never survive.
        """
        raw = text or ""
        core = _core()
        parse = getattr(core, "parse_provider_actions", None) if core else None
        if callable(parse):
            report = json.loads(parse(raw))
            return str(report.get("narration") or ""), list(report.get("actions") or [])
        actions, cut = _extract_actions(raw)
        body = raw[:cut] if cut is not None else raw
        return clean_gm_text(body), actions


def _intent(text: str, key: str, fallback) -> bool:
    core = _core()
    call = getattr(core, "player_intents", None) if core else None
    if callable(call):
        report = json.loads(call(json.dumps({"text": text or ""})))
        return bool(report.get(key))
    return fallback(text)


def gate_actions(actions: list) -> list:
    """Drop provider proposals that are not engine actions or that try to write state."""
    core = _core()
    call = getattr(core, "gate_provider_actions", None) if core else None
    if callable(call):
        report = json.loads(call(json.dumps(list(actions or []))))
        return list(report.get("actions") or [])
    kept = []
    for action in actions or []:
        if not isinstance(action, dict):
            continue
        kind = action.get("type")
        if not isinstance(kind, str) or kind not in KNOWN_ACTION_TYPES:
            continue
        if action.get("campaign") or action.get("state") or action.get("authoritative") is True:
            continue
        kept.append(action)
    return kept


def cancel_provider() -> None:
    core = _core()
    call = getattr(core, "provider_cancel", None) if core else None
    if callable(call):
        call()


def clear_provider_cancel() -> None:
    core = _core()
    call = getattr(core, "provider_clear_cancel", None) if core else None
    if callable(call):
        call()


def provider_cancelled() -> bool:
    core = _core()
    call = getattr(core, "provider_cancelled", None) if core else None
    return bool(call()) if callable(call) else False


def player_wants_to_look(text: str) -> bool:
    """True when the player is trying to see, not merely talking about seeing."""
    return _intent(text, "look", lambda t: bool(_LOOK_INTENT_RE.search(t or "")))


def player_wants_to_glance(text: str) -> bool:
    """True when the player is looking around, not searching for what is hidden."""
    return _intent(text, "glance", lambda t: bool(_GLANCE_INTENT_RE.search(t or "")))


def player_wants_to_search(text: str) -> bool:
    """True when the player is trying to find what a casual look would miss."""
    return _intent(text, "search", lambda t: bool(_SEARCH_INTENT_RE.search(t or "")))


def player_wants_to_take(text: str) -> bool:
    """True when the player is trying to pick something up."""
    return _intent(text, "take", lambda t: bool(_TAKE_INTENT_RE.search(t or "")))


def text_names_item(text: str, item_id: str, item_name: str) -> bool:
    """Whether the player's words name this object or place."""
    core = _core()
    call = getattr(core, "player_intents", None) if core else None
    if callable(call):
        report = json.loads(call(json.dumps({
            "text": text or "", "item_id": item_id or "", "item_name": item_name or "",
        })))
        return bool(report.get("names_item"))
    low = (text or "").lower()
    if not low:
        return False
    ident = (item_id or "").replace("-", " ").strip().lower()
    if ident and ident in low:
        return True
    for word in re.split(r"[^a-z0-9]+", (item_name or "").lower()):
        if len(word) >= 4 and re.search(rf"\b{re.escape(word)}\b", low):
            return True
    return False


def player_wants_to_move(text: str) -> bool:
    """True when the player is trying to go somewhere, not merely naming a place.

    Movement is an engine event the model must emit as a ``move``, but a small
    model narrates a crossing without emitting it. The session pairs this intent
    with a named reachable exit to inject the move, so the world cannot be stalled
    by a silent narration.
    """
    return _intent(text, "move", lambda t: bool(_MOVE_INTENT_RE.search(t or "")))


def player_stays_put(text: str) -> bool:
    """True when the words only look, read, talk or wait. Rust decides."""
    return _intent(text, "stay", lambda t: False)


def clean_gm_text(text: str) -> str:
    """Prose a player can read: no thinking, no action protocol, no *emphasis*."""
    core = _core()
    clean = getattr(core, "clean_gm_text", None) if core else None
    if callable(clean):
        return str(clean(text or ""))
    body = _strip_think(text or "")
    body = _remove_action_blobs(body)
    body = _EMPH_RE.sub(r"\1", body)
    body = re.sub(r"[ \t]+\n", "\n", body)
    body = re.sub(r"\n{3,}", "\n\n", body)
    return body.strip()


def _strip_think(text: str) -> str:
    text = _THINK_PAIR_RE.sub("", text)
    # A draft often arrives with only the closing tag. The answer is what follows it.
    if _THINK_CLOSE_RE.search(text):
        text = _THINK_CLOSE_RE.split(text)[-1]
    return re.sub(r"</?think>", "", text, flags=re.IGNORECASE)


def _brace_end(text: str, start: int) -> int:
    """Index just after the object that opens at ``start``, or -1."""
    if start < 0 or start >= len(text) or text[start] != "{":
        return -1
    depth = 0
    in_str = False
    esc = False
    for i in range(start, len(text)):
        ch = text[i]
        if in_str:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == '"':
            in_str = True
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return i + 1
    return -1


def _backtick_inside_json_string(text: str, start: int, at: int) -> bool:
    in_str = False
    esc = False
    for ch in text[start:at]:
        if in_str:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == '"':
            in_str = True
    return in_str


def _fence_close(text: str, after: int) -> int:
    """Index of the fence closer after ``after``, ignoring ``` inside a JSON string."""
    brace = text.find("{", after)
    early = text.find("```", after)
    if early < 0:
        return -1
    if brace < 0 or early < brace:
        return early
    if _backtick_inside_json_string(text, brace, early):
        end = _brace_end(text, brace)
        if end > 0:
            return text.find("```", end)
    return early


def _extract_actions(text: str) -> tuple[list, int | None]:
    """Return (actions, index of the first action block)."""
    actions: list = []
    spans: list[tuple[int, int]] = []

    def take(blob: str, start: int, end: int) -> None:
        try:
            block = json.loads(blob)
        except json.JSONDecodeError:
            return
        raw = block.get("actions") if isinstance(block, dict) else None
        if isinstance(raw, list):
            # A missing type is not an action. The small decider emits {} and
            # {"type": null}; running those only produces "Unknown action type: None".
            actions.extend(
                a for a in raw
                if isinstance(a, dict)
                and isinstance(a.get("type"), str)
                and accepted_action_type(a.get("type"))
            )
            spans.append((start, end))

    i = 0
    while True:
        m = _FENCE_RE.search(text, i)
        if not m:
            break
        close = _fence_close(text, m.end())
        if close < 0:
            i = m.end()
            continue
        brace = text.find("{", m.end(), close)
        end = _brace_end(text, brace) if brace >= 0 else -1
        if end > 0 and end <= close:
            take(text[brace:end], m.start(), close + 3)
        i = close + 3

    i = 0
    while True:
        k = text.find('"actions"', i)
        if k < 0:
            break
        if any(s <= k < e for s, e in spans):
            i = k + 9
            continue
        start = text.rfind("{", 0, k)
        end = _brace_end(text, start) if start >= 0 else -1
        if end > k and not any(s <= start < e for s, e in spans):
            take(text[start:end], start, end)
            i = end
        else:
            i = k + 9

    # Fallback: a small local model often emits a bare action object —
    # ``{"type": "move", "location": ...}`` — with no fence and no "actions"
    # wrapper, so the two passes above find nothing and the JSON leaks into the
    # narration (the action never runs). Catch bare objects that carry a known
    # action "type"; prose that merely contains braces is left untouched.
    if not spans:
        i = 0
        while True:
            brace = text.find("{", i)
            if brace < 0:
                break
            end = _brace_end(text, brace)
            if end <= 0:
                break
            try:
                obj = json.loads(text[brace:end])
            except json.JSONDecodeError:
                i = brace + 1
                continue
            if isinstance(obj, dict) and accepted_action_type(obj.get("type")):
                actions.append(obj)
                spans.append((brace, end))
                i = end
            else:
                i = brace + 1

    cut = min((s for s, _ in spans), default=None)
    return actions, cut


def _remove_action_blobs(text: str) -> str:
    """Drop leftover fences and action objects so a stored line can be re-read."""
    actions_spans: list[tuple[int, int]] = []
    i = 0
    while True:
        m = _FENCE_RE.search(text, i)
        if not m:
            break
        close = _fence_close(text, m.end())
        if close < 0:
            i = m.end()
            continue
        actions_spans.append((m.start(), close + 3))
        i = close + 3
    i = 0
    while True:
        k = text.find('"actions"', i)
        if k < 0:
            break
        if any(s <= k < e for s, e in actions_spans):
            i = k + 9
            continue
        start = text.rfind("{", 0, k)
        end = _brace_end(text, start) if start >= 0 else -1
        if end > k and not any(s <= start < e for s, e in actions_spans):
            actions_spans.append((start, end))
            i = end
        else:
            i = k + 9
    if not actions_spans:
        return text
    out = []
    cursor = 0
    for start, end in sorted(actions_spans):
        if start < cursor:
            continue
        out.append(text[cursor:start])
        cursor = end
    out.append(text[cursor:])
    return "".join(out)


SCRIPTED_HOLDING = "The moment hangs. The group waits, and the world holds its breath."


class ScriptedProvider(Provider):
    """Returns queued canned responses (narration + optional actions).

    Used for tests and as the offline fallback, so the slice is fully runnable and
    deterministic with no model present.
    """

    name = "scripted"

    def __init__(self, responses: list | None = None, fallback_narration: str =
                 SCRIPTED_HOLDING) -> None:
        self._queue = list(responses or [])
        self.fallback_narration = fallback_narration

    def chat(self, messages, *, system=None, **kwargs) -> ProviderResponse:
        if provider_cancelled():
            return ProviderResponse(narration="", actions=[], raw="", error="cancelled")
        if self._queue:
            item = self._queue[0]
            self._queue = self._queue[1:]
            if isinstance(item, ProviderResponse):
                return item
            if isinstance(item, str):
                # A raw model-style reply: run it through the same action protocol
                # a real model would, so the fenced-JSON path is exercised.
                narration, actions = self.parse_actions(item)
                return ProviderResponse(narration=narration, actions=actions, raw=item)
            if isinstance(item, dict):
                return ProviderResponse(narration=item.get("narration", ""),
                                       actions=item.get("actions", []), raw=json.dumps(item))
        return ProviderResponse(narration=self.fallback_narration, actions=[])


class _HttpProvider(Provider):
    def __init__(self, base_url: str, model: str, api_key: str | None = None,
                 timeout: float = 60.0) -> None:
        self.base_url = base_url.rstrip("/")
        self.model = model
        self.api_key = api_key
        self.timeout = timeout

    def _post(self, payload: dict) -> dict:
        req = urllib.request.Request(
            f"{self.base_url}/api/chat",
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        if self.api_key:
            req.add_header("Authorization", f"Bearer {self.api_key}")
        with urllib.request.urlopen(req, timeout=self.timeout) as resp:
            return json.loads(resp.read().decode("utf-8"))

    def chat(self, messages, *, system=None, **kwargs) -> ProviderResponse:
        core = _core()
        http = getattr(core, "provider_http_chat", None) if core else None
        if callable(http):
            kind = "openai" if self.name == "openai" else "ollama"
            report = json.loads(http(json.dumps({
                "kind": kind,
                "base_url": self.base_url,
                "model": self.model,
                "api_key": self.api_key or "",
                "timeout": self.timeout,
                "messages": messages,
                "system": system,
                "temperature": kwargs.get("temperature", 0.7),
                "think": kwargs.get("think", False),
                "format": kwargs.get("format"),
                "retries": kwargs.get("retries", 2),
            })))
            return ProviderResponse(
                narration=str(report.get("narration") or ""),
                actions=list(report.get("actions") or []),
                raw=str(report.get("raw") or ""),
                error=report.get("error"),
            )
        msgs = messages
        if system:
            msgs = [{"role": "system", "content": system}, *messages]
        payload = {"model": self.model, "messages": msgs, "stream": False,
                   "options": {"temperature": kwargs.get("temperature", 0.7)}}
        # Qwen3-class models default to a thinking channel and often return empty
        # ``content`` unless think is disabled — that looked like "GM did not answer".
        if kwargs.get("think") is not None:
            payload["think"] = bool(kwargs.get("think"))
        else:
            payload["think"] = False
        # A JSON constraint for a structured decision call (the routed decider):
        # Ollama honours "json" or a JSON schema, so the model cannot leak prose.
        fmt = kwargs.get("format")
        if fmt is not None:
            payload["format"] = fmt
        if provider_cancelled():
            return ProviderResponse(narration="", actions=[], raw="", error="cancelled")
        _dbg = bool(os.environ.get("DM_PROVIDER_DEBUG"))
        _t0 = time.perf_counter()
        err: str | None = None
        try:
            data = self._post(payload)
            # Ollama sometimes returns HTTP 200 with an error body.
            if isinstance(data, dict) and data.get("error"):
                err = str(data.get("error"))
                content = ""
                print(f"[provider] ERR {time.perf_counter()-_t0:.1f}s "
                      f"{self.model}: {err}", file=sys.stderr, flush=True)
            else:
                msg = data.get("message") or {}
                content = msg.get("content", "") or ""
                thinking = msg.get("thinking", "") or ""
                # Fallback: if content is empty but thinking holds the answer, use it.
                if not str(content).strip() and str(thinking).strip():
                    content = thinking
                if _dbg:
                    print(f"[provider] OK  {time.perf_counter()-_t0:.1f}s "
                          f"reason={data.get('done_reason')} "
                          f"content={len(content)}c thinking={len(thinking)}c",
                          file=sys.stderr, flush=True)
        except Exception as _e:
            content = ""
            err = f"{type(_e).__name__}: {_e}"
            if _dbg:
                import traceback
                print(f"[provider] ERR {time.perf_counter()-_t0:.1f}s "
                      f"{err}", file=sys.stderr, flush=True)
                traceback.print_exc(file=sys.stderr)
            else:
                print(f"[provider] {err}", file=sys.stderr, flush=True)
        if provider_cancelled():
            return ProviderResponse(narration="", actions=[], raw="", error="cancelled")
        narration, actions = self.parse_actions(content)
        return ProviderResponse(narration=narration, actions=actions, raw=content, error=err)


class OllamaProvider(_HttpProvider):
    """Local Ollama at http://localhost:11434 (default for a home/phone host)."""

    name = "ollama"

    def __init__(self, model: str | None = None, base_url: str | None = None,
                 timeout: float = 120.0) -> None:
        super().__init__(
            base_url or os.environ.get("DM_OLLAMA_URL", "http://localhost:11434"),
            model or os.environ.get("DM_MODEL", "qwen3:8b"),
            api_key=None,
            timeout=timeout,
        )

    @classmethod
    def if_available(cls, model: str | None = None) -> "OllamaProvider | None":
        """Return a provider only if the Ollama server is reachable."""
        p = cls(model=model)
        try:
            urllib.request.urlopen(p.base_url.rstrip("/") + "/api/tags", timeout=3).read()
            return p
        except Exception:
            return None


class OpenAICompatibleProvider(_HttpProvider):
    """A *temporary* cloud fallback (OpenAI-compatible /v1/chat/completions).

    Used only to separate "is the experience fun?" from "can the hardware run it?".
    Costs and consent implications are tracked separately (D-007).
    """

    name = "openai"

    def __init__(self, model: str | None = None, base_url: str | None = None,
                 api_key: str | None = None, timeout: float = 60.0) -> None:
        base = (base_url or os.environ.get("DM_OPENAI_URL", "https://api.openai.com/v1")).rstrip("/")
        super().__init__(base + "" if base.endswith("/v1") else base + "/v1",
                         model or os.environ.get("DM_OPENAI_MODEL", "gpt-4o-mini"),
                         api_key=api_key or os.environ.get("DM_OPENAI_KEY"),
                         timeout=timeout)

    def _post(self, payload: dict) -> dict:
        req = urllib.request.Request(
            f"{self.base_url}/chat/completions",
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        if self.api_key:
            req.add_header("Authorization", f"Bearer {self.api_key}")
        with urllib.request.urlopen(req, timeout=self.timeout) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        return {"message": {"content": (data.get("choices") or [{}])[0].get("message", {}).get("content", "")}}


class RoutedProvider(Provider):
    """Two models, one turn: a small, fast, JSON-constrained model *decides* the
    engine actions; a larger model *narrates* the engine's resolved result.

    The decision is authoritative and is made *before* the engine resolves it, so the
    narrator never guesses an outcome it cannot know — the 'guess-then-discard' path
    of a single free-form model is retired. The two back-ends are independent
    Providers, so each can be a different local model: a 230M decider + an 8B
    narrator, for example. The decider emits actions only (no narration); the
    narrator writes the scene from the resolved result.

    ``is_routed`` / ``needs_separate_narration`` let the session run the
    decide → resolve → narrate sequence: the decider's empty narration is always
    replaced by the narrator's prose, so a routed turn still speaks.
    """

    name = "routed"
    is_routed = True
    needs_separate_narration = True

    def __init__(self, decider: Provider, narrator: Provider, *,
                 decision_format: str | None = "json") -> None:
        self.decider = decider
        self.narrator = narrator
        self.decision_format = decision_format
        # A composite model label, for the startup banner and logs.
        self.model = f"{getattr(decider, 'model', '?')} \u2192 {getattr(narrator, 'model', '?')}"

    def chat(self, messages: list[dict], *, system: str | None = None,
             phase: str = "decide", **kwargs) -> ProviderResponse:
        if phase == "narrate":
            r = self.narrator.chat(messages, system=system, **kwargs)
            return ProviderResponse(
                narration=r.narration, actions=r.actions, raw=r.raw, error=r.error)
        # decide: the small model picks the engine actions, JSON-constrained, and
        # writes nothing for the player to read — the narrator does that after the
        # engine resolves the actions.
        decide_kwargs = dict(kwargs)
        if self.decision_format is not None:
            decide_kwargs["format"] = self.decision_format
        r = self.decider.chat(messages, system=system, **decide_kwargs)
        if r.error or (not r.actions and not (r.raw or "").strip()):
            # Dead / overloaded tiny decider must not blank the whole turn.
            print(
                f"[provider] decider failed"
                f"{f' ({r.error})' if r.error else ''}; falling back to narrator",
                file=sys.stderr,
                flush=True,
            )
            r = self.narrator.chat(messages, system=system, **decide_kwargs)
        return ProviderResponse(
            narration="", actions=r.actions, raw=r.raw, error=r.error)


def build_provider(name: str | None = None, *, model: str | None = None,
                   decider_model: str | None = None,
                   narrator_model: str | None = None,
                   auto_local: bool = True) -> Provider:
    """Pick a provider. Defaults to local Ollama if reachable, else Scripted.

    ``routed`` splits a turn across two models: a fast, JSON-constrained *decider*
    (default LFM2.5-230M) and a *narrator* (default ``model`` / ``qwen3:8b``) — the
    decider decides the engine actions, the narrator narrates the resolved result.
    """
    name = (name or os.environ.get("DM_PROVIDER", "auto")).lower()
    core = _core()
    build = getattr(core, "provider_build", None) if core else None
    if callable(build) and name in ("auto", "ollama", "local", "scripted", "offline"):
        report = json.loads(build(json.dumps({
            "name": name,
            "model": model,
            "auto_local": auto_local,
            "ollama_url": os.environ.get("DM_OLLAMA_URL", "http://localhost:11434"),
        })))
        if report.get("name") == "scripted":
            return ScriptedProvider()
        if report.get("ok") is False:
            raise RuntimeError(str(report.get("error") or "provider unavailable"))
    if name in ("routed", "split"):
        dec = OllamaProvider.if_available(
            model=decider_model
            or os.environ.get("DM_DECIDER_MODEL")
            or "hf.co/LiquidAI/LFM2.5-230M-GGUF:Q4_K_M",
        )
        nar = OllamaProvider.if_available(
            model=narrator_model or model
            or os.environ.get("DM_NARRATOR_MODEL")
            or os.environ.get("DM_MODEL")
            or "qwen3:8b",
        )
        if dec is None or nar is None:
            if auto_local:
                return ScriptedProvider()  # degrade: no server, no model
            raise RuntimeError("routed provider needs a reachable decider and narrator")
        return RoutedProvider(dec, nar)
    if name in ("scripted", "offline"):
        return ScriptedProvider()
    if name in ("ollama", "local"):
        p = OllamaProvider.if_available(model=model)
        if p:
            return p
        if auto_local:
            return ScriptedProvider()  # local-first but no server up → degrade gracefully
        raise RuntimeError("Ollama not reachable at " + (OllamaProvider().base_url))
    if name == "openai":
        return OpenAICompatibleProvider(model=model)
    if name == "auto":
        p = OllamaProvider.if_available(model=model)
        return p if p else ScriptedProvider()
    raise ValueError(f"unknown provider: {name!r}")
