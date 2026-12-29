"""Presence, command application, and prompt delivery for one saved campaign.

The Rust host stores the campaign once. Each connection reads that save.
A command with no attached session is refused and the save stays as it was.
The live table, the CLI, and the GM desk ask this host to apply an attached
procedure command. A catalog command that is not a procedure command stays
on the Python host after the presence check. Presence is written beside the
campaign so a restart keeps the same seats.
"""

from __future__ import annotations

import json

from .procedures import ProcedureError

CLI_CONNECTION = "cli"
_READ_ONLY_OPS = frozenset({"view", "gate", "prompt", "project"})

# These requests carry a campaign's logs without reading or showing them.
_LOG_ONLY_CARRIED = frozenset({"save", "gate", "attach", "claim", "detach"})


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


def _swap_logs(state: dict, extra: list, swap) -> tuple[dict, list]:
    """The state and the extra campaigns with ``swap`` applied to each of their logs."""
    def one(campaign):
        if not isinstance(campaign, dict):
            return campaign
        campaign = dict(campaign)
        if isinstance(campaign.get("events"), list):
            campaign["events"] = swap(campaign["events"])
        for part in ("session", "procedure_state"):
            held = campaign.get(part)
            if isinstance(held, dict) and isinstance(held.get("command_log"), dict):
                campaign[part] = {**held, "command_log": swap(held["command_log"])}
        return campaign

    out = dict(state)
    for part in ("campaigns", "previous"):
        if isinstance(out.get(part), dict):
            out[part] = {key: one(campaign) for key, campaign in out[part].items()}
    return out, [one(campaign) for campaign in extra]


def _call_without_logs(request: dict) -> dict:
    """Send a request with a short mark where each log stood, then put the logs back.

    The logs are most of a long game's campaign, and the host only copies them. It
    reads one row of the command log, the one that says this command was played.
    """
    held: list = []
    command = request.get("command")
    asked = command.get("id") if isinstance(command, dict) else None

    def mark(log):
        name = f"held-log:{len(held)}"
        held.append(log)
        if isinstance(log, list):
            return [name]
        # The next command is numbered after the last one.
        last = max((row["seq"] for row in log.values()
                    if isinstance(row, dict) and isinstance(row.get("seq"), int)), default=0)
        return {name: {"seq": last}, **({asked: log[asked]} if asked in log else {})}

    def fill(log):
        name = next((key for key in log if isinstance(key, str) and key.startswith("held-log:")),
                    None)
        if name is None:
            return log
        kept = held[int(name.partition(":")[2])]
        if isinstance(log, list):
            return kept
        return {**kept, **{key: row for key, row in log.items() if key != name}}

    state, (campaign,) = _swap_logs(request["state"], [request.get("campaign")], mark)
    sent = {**request, "state": state}
    if "campaign" in request:
        sent["campaign"] = campaign
    body = _call(sent)
    body["state"], (view,) = _swap_logs(body["state"], [body.get("view")], fill)
    if "view" in body:
        body["view"] = view
    return body


class SessionHost:
    """One saved campaign and the connections that can see it."""

    def __init__(self, state: dict | None = None, *, store=None, path: str | None = None,
                 campaign_id: str | None = None):
        self.state = state if state is not None else {"campaigns": {}, "connections": {}}
        self.store = store
        self.path = path if path is not None else getattr(store, "path", None)
        self.campaign_id = campaign_id
        self._restored = True
        # A write that failed is owed, even if the next request changes nothing.
        self._unwritten = False

    def hold(self) -> dict:
        """This state, to put back if the command does not finish.

        Every request replaces the state. Only roles and receipts are written in
        place, so those are the parts that need their own copy.
        """
        held = dict(self.state)
        for part in ("roles", "receipts"):
            if isinstance(held.get(part), dict):
                held[part] = dict(held[part])
        return held

    def save(self, campaign_id: str, campaign: dict, *, write: bool = True) -> dict:
        self.campaign_id = campaign_id
        body = self._op("save", campaign_id=campaign_id, campaign=campaign)
        if write:
            self.persist()
        return body

    def attach(self, connection_id: str, campaign_id: str) -> dict:
        before = self.state
        body = self._op("attach", connection_id=connection_id, campaign_id=campaign_id)
        self._persist_change(before)
        return body

    def claim(self, connection_id: str, seat: str, claim_id: str) -> dict:
        """Record the party seat this connection already proved on the live table."""
        before = self.state
        body = self._op(
            "claim",
            connection_id=connection_id,
            seat=seat,
            claim_id=claim_id,
        )
        self._persist_change(before)
        return body

    def detach(self, connection_id: str) -> dict:
        body = self._op("detach", connection_id=connection_id)
        self.persist()
        return body

    def view(self, connection_id: str) -> dict:
        return self._op("view", connection_id=connection_id)

    def gate(self, connection_id: str) -> dict:
        """Ask whether this connection is attached. The gate does not apply."""
        return self._op("gate", connection_id=connection_id)

    def mark_role(self, connection_id: str, role: str) -> None:
        """Record the role this live connection already authenticated."""
        roles = self.state.setdefault("roles", {})
        if not isinstance(roles, dict):
            roles = {}
            self.state["roles"] = roles
        roles[str(connection_id)] = "gm" if role == "gm" else "player"

    def submit(self, connection_id: str, command: dict) -> dict:
        """Ask the presence gate. The live host still applies an attached command."""
        return self._op("gate", connection_id=connection_id, command=command)

    def apply(self, connection_id: str, command: dict, *, write: bool = True) -> dict:
        """Apply an attached procedure command on the native host."""
        body = self._op("submit", connection_id=connection_id, command=command, logs=write)
        if not write:
            # The live commit builds each seat's view itself. This one has no event log.
            body.pop("view", None)
        if write and body.get("applied"):
            self.persist()
        return body

    def apply_procedure(self, connection_id: str, command: dict, session: dict, *,
                        roller=None, drawn=None, role: str = "player", hold: bool = False) -> dict:
        """Publish the command session, apply it on the native host, then finish rolls.

        The host adapter reads the unredacted session from the saved campaign.
        A player result is projected separately. A refusal leaves the save as it was.
        A host receipt is not persisted here. The live campaign commit publishes it.
        A retry before that commit applies again. A retry after that commit returns
        the stored outcome, not the session written for this attempt.
        """
        from . import core_bridge

        campaign_id = self.state.get("connections", {}).get(connection_id)
        if not campaign_id:
            return self.submit(connection_id, command)
        self.mark_role(connection_id, role)
        held = self.hold()
        if self._receipt_for(command) is not None:
            applied = self.apply(connection_id, command, write=False)
            if applied.get("duplicate"):
                stored = self._receipt_for(command)
                result = _unredacted_result(stored or applied, str(campaign_id))
                result["duplicate"] = True
                result["ok"] = True
                return result
            self.state = held
            return applied
        campaign = dict(self.state.get("campaigns", {}).get(campaign_id) or {})
        campaign["session"] = session
        saved = self.save(str(campaign_id), campaign, write=False)
        if not saved.get("ok"):
            self.state = held
            raise ProcedureError(str(saved.get("message") or "could not save the campaign"))
        applied = self.apply(connection_id, command, write=False)
        if applied.get("duplicate"):
            stored = self._receipt_for(command)
            self.state = held
            result = _unredacted_result(stored or applied, str(campaign_id))
            result["duplicate"] = True
            result["ok"] = True
            return result
        if not applied.get("ok") or not applied.get("applied"):
            self.state = held
            return applied
        result = _unredacted_result(applied, str(campaign_id))
        if roller is not None and not result.get("duplicate"):
            if not (hold and result.get("status") == "waiting_roll"):
                try:
                    result = core_bridge._supply_faces(
                        result, roller, command, list(drawn or []),
                    )
                except ProcedureError:
                    self.state = held
                    raise
            campaign = dict(self.state.get("campaigns", {}).get(campaign_id) or {})
            if isinstance(result.get("session"), dict):
                campaign["session"] = result["session"]
            if result.get("status"):
                campaign["status"] = result["status"]
            saved = self.save(str(campaign_id), campaign, write=False)
            if not saved.get("ok"):
                self.state = held
                raise ProcedureError(str(saved.get("message") or "could not save the campaign"))
        result["command"] = str(command.get("type") or "")
        result["ok"] = True
        receipt = result.get("receipt") if isinstance(result.get("receipt"), dict) else {}
        receipt.setdefault("schema", core_bridge.RECEIPT_SCHEMA)
        receipt.setdefault("command", result["command"])
        receipt.setdefault("status", result.get("status"))
        if command.get("id") and "id" not in receipt:
            receipt["id"] = command["id"]
        result["receipt"] = receipt
        return result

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

    def _persist_change(self, before: dict) -> None:
        """Write only when the request changed something. A seat asks again with every request."""
        if self._unwritten or self.state != before:
            self.persist()

    def persist(self) -> dict | None:
        """Write presence through the live store when a campaign file is open."""
        self._unwritten = True
        written = self._write()
        self._unwritten = False
        return written

    def _write(self) -> dict | None:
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
            hook = getattr(self.store, "crash_after", None)
            try:
                native.save_session_host(str(campaign_id), self.to_json(), hook)
            except Exception as exc:
                if "crash after" in str(exc):
                    from .state import _hold_crash_if_asked
                    _hold_crash_if_asked(hook or "session")
                    raise OSError(str(exc)) from exc
                if "store is closed" in str(exc):
                    return None
                raise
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
                self._restored = True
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

    def _receipt_for(self, command: dict) -> dict | None:
        command_id = command.get("id") if isinstance(command, dict) else None
        receipts = self.state.get("receipts") if isinstance(self.state, dict) else None
        if not isinstance(command_id, str) or not command_id or not isinstance(receipts, dict):
            return None
        stored = receipts.get(command_id)
        return stored if isinstance(stored, dict) else None

    def remember_settled(self, command_id: str, spec: dict, result: dict) -> None:
        """Keep the desk outcome with the host receipt until the campaign commit."""
        if not isinstance(command_id, str) or not command_id or not isinstance(result, dict):
            return
        receipts = self.state.get("receipts") if isinstance(self.state, dict) else None
        if not isinstance(receipts, dict):
            return
        stored = receipts.get(command_id)
        if not isinstance(stored, dict):
            return
        stored = dict(stored)
        stored["settled"] = json.loads(json.dumps(result))
        stored["settled_spec"] = json.loads(json.dumps(spec))
        receipts[command_id] = stored

    def replay_settled(self, command_id: str, spec: dict) -> dict | None:
        """The stored outcome for this command id, or None.

        A desk answer names the decision. An execute_action retry may omit it.
        Those are the same command. A different value, a different named actor,
        or two named decisions that disagree, is a conflict.
        """
        stored = self._receipt_for({"id": command_id})
        if stored is None:
            return None
        settled = stored.get("settled")
        if not isinstance(settled, dict):
            return None
        prior = stored.get("settled_spec")
        if isinstance(prior, dict) and _settled_conflict(prior, spec if isinstance(spec, dict) else {}):
            from .engine import EngineError
            raise EngineError("command payload conflict")
        delivered = dict(settled)
        delivered["duplicate"] = True
        return delivered

    def _op(self, op: str, *, logs: bool = True, **fields) -> dict:
        """Send one request. Only the receipt it could name goes with it.

        Receipts are most of a long game's save. The first request after a
        restore sends them all, so the host can trim any an older version wrote.
        ``logs`` is false when the caller does not need the answer's event log.
        """
        send = _call_without_logs if op in _LOG_ONLY_CARRIED or not logs else _call
        receipts = self.state.get("receipts")
        if self._restored or not isinstance(receipts, dict) or op == "persist":
            body = send({"op": op, "state": self.state, **fields})
        else:
            stored = self._receipt_for(fields.get("command"))
            sent = {fields["command"]["id"]: stored} if stored is not None else {}
            body = send({"op": op, "state": {**self.state, "receipts": sent}, **fields})
            body["state"]["receipts"] = {**receipts, **(body["state"].get("receipts") or {})}
        # A question changes nothing. Writing its older copy back would undo a
        # detach that another request made while the host was answering.
        if op not in _READ_ONLY_OPS:
            self.state = body["state"]
            self._restored = False
        return body


def _settled_payload(spec: dict) -> dict:
    """The player fields that identify a settled answer, cancel, or action."""
    from .session import _EXECUTION_CONTEXT

    return {
        key: value for key, value in spec.items()
        if key != "command_id" and key not in _EXECUTION_CONTEXT
    }


def _settled_conflict(prior: dict, spec: dict) -> bool:
    """True when the retry is a different player request.

    A desk answer names the decision. An execute_action retry may omit it and
    let the open choice fill it in. That omission is the same command. A desk
    answer may also omit the actor. A different value, two named actors that
    disagree, or two named decisions that disagree, is a conflict.
    """
    left = _settled_payload(prior)
    right = _settled_payload(spec)
    if left.get("type") in ("procedure_answer", "procedure_cancel"):
        if not left.get("decision") or not right.get("decision"):
            left.pop("decision", None)
            right.pop("decision", None)
    if not left.get("actor") or not right.get("actor"):
        left.pop("actor", None)
        right.pop("actor", None)
    return left != right


def campaign_snapshot(engine) -> dict:
    """The saved campaign a connection reads. Timestamps are not part of it."""
    return json.loads(json.dumps(engine.campaign.state_signature(), default=str))


def _unredacted_result(applied: dict, campaign_id: str) -> dict:
    """The command outcome the host stored. A player projection is not this record."""
    result = dict(applied.get("result") or {})
    state = applied.get("state") if isinstance(applied.get("state"), dict) else {}
    campaign = (state.get("campaigns") or {}).get(campaign_id)
    if isinstance(campaign, dict) and isinstance(campaign.get("session"), dict):
        result["session"] = campaign["session"]
        if campaign.get("status") and "status" not in result:
            result["status"] = campaign["status"]
    if isinstance(applied.get("receipt"), dict):
        result["receipt"] = applied["receipt"]
    return result


def bind_engine_session(engine, host: SessionHost, connection_id: str, *, role: str = "gm") -> None:
    """Point this engine at the session host that applies its procedure commands."""
    engine.session_host = host
    engine.session_connection_id = connection_id
    engine.session_role = "gm" if role == "gm" else "player"
    host.mark_role(connection_id, engine.session_role)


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
    bind_engine_session(engine, host, CLI_CONNECTION, role="gm")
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
