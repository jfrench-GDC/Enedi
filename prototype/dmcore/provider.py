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
slice, where a specific 27B model's formatting can't be relied on.
"""
from __future__ import annotations

import json
import os
import re
import urllib.request
from abc import ABC, abstractmethod
from dataclasses import dataclass, field

# The fenced JSON action protocol. A model may append this block to its narration.
_ACTIONS_RE = re.compile(r"```json\s*(\{.*?\})\s*```", re.DOTALL)


@dataclass
class ProviderResponse:
    narration: str
    actions: list = field(default_factory=list)
    raw: str = ""


class Provider(ABC):
    name = "base"

    @abstractmethod
    def chat(self, messages: list[dict], *, system: str | None = None,
             **kwargs) -> ProviderResponse:
        ...

    # -- shared: pull actions out of the model's text --
    @staticmethod
    def parse_actions(text: str) -> tuple[str, list]:
        """Split a model reply into (narration, actions). Robust to missing/malformed blocks."""
        actions: list = []
        narration = text
        m = _ACTIONS_RE.search(text)
        if m:
            narration = (text[: m.start()] + text[m.end():]).strip()
            try:
                block = json.loads(m.group(1))
                raw_actions = block.get("actions", block if isinstance(block, list) else [])
                if isinstance(raw_actions, list):
                    actions = raw_actions
            except (json.JSONDecodeError, AttributeError):
                actions = []  # malformed block → ignore, keep narration
        return narration.strip(), actions


class ScriptedProvider(Provider):
    """Returns queued canned responses (narration + optional actions).

    Used for tests and as the offline fallback, so the slice is fully runnable and
    deterministic with no model present.
    """

    name = "scripted"

    def __init__(self, responses: list | None = None, fallback_narration: str =
                 "The moment hangs. The group waits, and the world holds its breath.") -> None:
        self._queue = list(responses or [])
        self.fallback_narration = fallback_narration

    def chat(self, messages, *, system=None, **kwargs) -> ProviderResponse:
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
        msgs = messages
        if system:
            msgs = [{"role": "system", "content": system}, *messages]
        payload = {"model": self.model, "messages": msgs, "stream": False,
                   "options": {"temperature": kwargs.get("temperature", 0.7)}}
        try:
            data = self._post(payload)
            content = (data.get("message") or {}).get("content", "")
        except Exception:
            content = ""
        return ProviderResponse(*self.parse_actions(content), raw=content)


class OllamaProvider(_HttpProvider):
    """Local Ollama at http://localhost:11434 (default for a home/phone host)."""

    name = "ollama"

    def __init__(self, model: str | None = None, base_url: str | None = None,
                 timeout: float = 120.0) -> None:
        super().__init__(
            base_url or os.environ.get("DM_OLLAMA_URL", "http://localhost:11434"),
            model or os.environ.get("DM_MODEL", "qwen3.8:27b-mlx"),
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


def build_provider(name: str | None = None, *, model: str | None = None,
                   auto_local: bool = True) -> Provider:
    """Pick a provider. Defaults to local Ollama if reachable, else Scripted."""
    name = (name or os.environ.get("DM_PROVIDER", "auto")).lower()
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
