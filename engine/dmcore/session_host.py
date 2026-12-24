"""Presence and prompt delivery for one saved campaign.

The Rust host stores the campaign once. Each connection reads that save.
A command with no attached session is refused and the save stays as it was.
The live table, the CLI, and the GM desk ask this gate before they write a
command. An attached live command is still applied by the Python host.
Presence is written beside the campaign so a restart keeps the same seats.
"""

from __future__ import annotations

import json

from .procedures import ProcedureError

CLI_CONNECTION = "cli"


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


def _native_store(store):
    native = getattr(store, "_native", None) if store is not None else None
    if native is None:
        return None
    if not callable(getattr(native, "save_session_host", None)):
        return None
    if not callable(getattr(native, "load_session_host", None)):
        return None
    return native


class SessionHost:
    """One saved campaign and the connections that can see it."""

    def __init__(self, state: dict | None = None, *, store=None, path: str | None = None,
                 campaign_id: str | None = None):
        self.state = state if state is not None else {"campaigns": {}, "connections": {}}
        self.store = store
        self.path = path if path is not None else getattr(store, "path", None)
        self.campaign_id = campaign_id

    def save(self, campaign_id: str, campaign: dict) -> dict:
        self.campaign_id = campaign_id
        body = self._op("save", campaign_id=campaign_id, campaign=campaign)
        self.persist()
        return body

    def attach(self, connection_id: str, campaign_id: str) -> dict:
        body = self._op("attach", connection_id=connection_id, campaign_id=campaign_id)
        self.persist()
        return body

    def detach(self, connection_id: str) -> dict:
        body = self._op("detach", connection_id=connection_id)
        self.persist()
        return body

    def view(self, connection_id: str) -> dict:
        return self._op("view", connection_id=connection_id)

    def submit(self, connection_id: str, command: dict) -> dict:
        """Ask the presence gate. The live host still applies an attached command."""
        return self._op("gate", connection_id=connection_id, command=command)

    def prompt(self, connection_id: str, *, seat: str | None = None, role: str = "gm") -> dict:
        return self._op(
            "prompt",
            connection_id=connection_id,
            seat=seat or connection_id,
            role=role,
        )

    def project(self, connection_id: str, *, seat: str | None = None, role: str = "player") -> dict:
        return self._op(
            "project",
            connection_id=connection_id,
            seat=seat or connection_id,
            role=role,
        )

    def persist(self) -> dict | None:
        """Write presence through the live store when a campaign file is open."""
        campaign_id = self.campaign_id
        if not campaign_id:
            campaigns = self.state.get("campaigns") if isinstance(self.state, dict) else None
            if isinstance(campaigns, dict) and len(campaigns) == 1:
                campaign_id = next(iter(campaigns))
                self.campaign_id = campaign_id
        if not campaign_id:
            return None
        native = _native_store(self.store)
        if native is not None:
            native.save_session_host(str(campaign_id), self.to_json())
            return {"ok": True, "code": "PERSISTED", "state": self.state}
        path = self.path
        if not path or path == ":memory:":
            return None
        return self._op("persist", path=path, campaign_id=campaign_id)

    def restore(self, campaign_id: str) -> dict:
        self.campaign_id = campaign_id
        native = _native_store(self.store)
        if native is not None:
            raw = native.load_session_host(str(campaign_id))
            if raw:
                state = json.loads(raw)
                if not isinstance(state, dict):
                    raise ProcedureError("session host state must be an object")
                self.state = state
                return {"ok": True, "code": "RESTORED", "state": self.state}
            return {"ok": True, "code": "RESTORED", "state": self.state}
        path = self.path
        if not path or path == ":memory:":
            return {"ok": True, "code": "RESTORED", "state": self.state}
        body = _call({"op": "restore", "path": path, "campaign_id": campaign_id})
        self.state = body["state"]
        return body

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


def campaign_snapshot(engine) -> dict:
    """The saved campaign a connection reads. Timestamps are not part of it."""
    return json.loads(json.dumps(engine.campaign.state_signature(), default=str))


def open_cli_presence(engine) -> SessionHost:
    """Save this CLI campaign once and attach the CLI connection to it."""
    store = getattr(engine, "store", None)
    host = SessionHost(store=store, path=getattr(store, "path", None),
                       campaign_id=str(engine.campaign.id))
    host.restore(str(engine.campaign.id))
    campaign_id = str(engine.campaign.id)
    saved = host.save(campaign_id, campaign_snapshot(engine))
    if not saved.get("ok"):
        raise ProcedureError(str(saved.get("message") or "could not save the campaign"))
    attached = host.attach(CLI_CONNECTION, campaign_id)
    if not attached.get("ok"):
        raise ProcedureError(str(attached.get("message") or "could not attach the CLI"))
    return host


def publish_cli_campaign(host: SessionHost, engine) -> None:
    """Replace the saved CLI campaign after a turn that changed it."""
    saved = host.save(str(engine.campaign.id), campaign_snapshot(engine))
    if not saved.get("ok"):
        raise ProcedureError(str(saved.get("message") or "could not save the campaign"))


def deliver_prompt(host: SessionHost, connection_id: str, campaign, *,
                   seat: str | None = None, role: str = "gm"):
    """Return the prompt this connection may answer after the session check.

    A missing session returns no prompt. A player does not receive a GM pause.
    The host still reads a Python pin through ``gm_prompt`` when Rust has no
    waiting label.
    """
    from .procedure_play import gm_prompt

    viewed = host.view(connection_id)
    if not viewed.get("ok"):
        return None
    delivered = host.prompt(connection_id, seat=seat, role=role)
    prompt = delivered.get("prompt")
    if isinstance(prompt, dict) and prompt.get("prompt"):
        if role != "gm" and prompt.get("participant") == "gm":
            return None
        return prompt
    if role == "gm":
        return gm_prompt(campaign)
    return None
