"""Presence for one saved campaign.

The Rust host stores the campaign once. Each connection reads that save.
A command with no attached session is refused and the save stays as it was.
An attached command is not applied here. The live table server asks this
gate before it writes a command. The CLI still runs its own session.
"""

from __future__ import annotations

import json

from .procedures import ProcedureError


def _core():
    try:
        import enedi_core
    except ImportError as exc:
        raise ProcedureError(
            "SESSION_HOST_UNAVAILABLE: the Rust core is not installed"
        ) from exc
    function = getattr(enedi_core, "session_host", None)
    if not callable(function):
        raise ProcedureError("SESSION_HOST_UNAVAILABLE: this core has no session host")
    return function


def _call(request: dict) -> dict:
    try:
        body = json.loads(_core()(json.dumps(request)))
    except ValueError as exc:
        raise ProcedureError(str(exc)) from exc
    if not isinstance(body, dict) or not isinstance(body.get("state"), dict):
        raise ProcedureError("session host returned no state")
    return body


class SessionHost:
    """One saved campaign and the connections that can see it."""

    def __init__(self, state: dict | None = None):
        self.state = state if state is not None else {"campaigns": {}, "connections": {}}

    def save(self, campaign_id: str, campaign: dict) -> dict:
        return self._op("save", campaign_id=campaign_id, campaign=campaign)

    def attach(self, connection_id: str, campaign_id: str) -> dict:
        return self._op("attach", connection_id=connection_id, campaign_id=campaign_id)

    def detach(self, connection_id: str) -> dict:
        return self._op("detach", connection_id=connection_id)

    def view(self, connection_id: str) -> dict:
        return self._op("view", connection_id=connection_id)

    def submit(self, connection_id: str, command: dict) -> dict:
        return self._op("submit", connection_id=connection_id, command=command)

    def to_json(self) -> str:
        return json.dumps(self.state)

    @classmethod
    def from_json(cls, raw: str) -> SessionHost:
        state = json.loads(raw)
        if not isinstance(state, dict):
            raise ProcedureError("session host state must be an object")
        return cls(state)

    def _op(self, op: str, **fields) -> dict:
        body = _call({"op": op, "state": self.state, **fields})
        self.state = body["state"]
        return body
