"""Choose the procedure executor: this package's Python runner, or the Rust core.

The Rust core (``core/`` in the repository, Python module ``enedi_core``) ships a
compiler first. An executor must reproduce every golden tape in
``tests/golden/procedure_tapes.json``. ``Host`` stays on Python unless a campaign
names an executor. A new blank campaign selects Rust when this module is
installed, and the save keeps that choice. A missing module is an error for a
campaign that already selected Rust, never a silent fall back to Python.

Build the module from the repository root with::

    python3 -m pip install maturin
    maturin develop --release -m core/Cargo.toml
"""

from __future__ import annotations

import json

from .procedures import ProcedureError, Runner, _checked, resume as python_resume

PYTHON = "python"
RUST = "rust"
EXECUTORS = (PYTHON, RUST)
COMMAND_SCHEMA = 1
RECEIPT_SCHEMA = 1
# Same string Rust publishes as `AUTHORING_FORMAT` / `authoring_v2`.
AUTHORING_FORMAT = "authoring_v2"

_python_gameplay_enabled = True


def python_gameplay_enabled() -> bool:
    """False only while a test is proving Rust can run a campaign alone."""
    return _python_gameplay_enabled


def require_python_gameplay(step: str) -> None:
    """Legacy evaluation stays available until a campaign is pinned to Rust."""
    if not _python_gameplay_enabled:
        raise ProcedureError(f"PYTHON_GAMEPLAY_DISABLED: {step}")


class python_gameplay_disabled:
    """Run a block with Python gameplay evaluation refused."""

    def __enter__(self):
        global _python_gameplay_enabled
        self._previous = _python_gameplay_enabled
        _python_gameplay_enabled = False
        return self

    def __exit__(self, *_exc) -> None:
        global _python_gameplay_enabled
        _python_gameplay_enabled = self._previous


def rust_available() -> bool:
    try:
        import enedi_core
    except ImportError:
        return False
    return all(callable(getattr(enedi_core, name, None)) for name in ("start", "resume"))


def wave3_document(family: str) -> dict:
    """Load an authored wave 3 overlay from the Rust core.

    The overlay is data. This caller does not evaluate a check.
    """
    try:
        from enedi_core import wave3_document as load
    except ImportError as exc:
        raise ProcedureError("COMPILER_UNAVAILABLE: install the Rust authoring module") from exc
    return _call(load, str(family))


def creation_plan(command: str, plan: dict, sheet: dict | None = None):
    """Run a rulebook's own creation section: ``check``, ``form`` or ``faults``."""
    try:
        from enedi_core import creation_rules as run
    except ImportError as exc:
        raise ProcedureError("COMPILER_UNAVAILABLE: install the Rust authoring module") from exc
    return _call(run, command, json.dumps(plan), json.dumps(sheet or {}))


def compile_authoring(document: dict) -> dict:
    """Compile a document in ``AUTHORING_FORMAT``.

    A missing format, or any other format string, comes back as a report
    diagnostic ``UNKNOWN_FORMAT`` (``path``, ``code``, ``message``). No
    runtime substitution.
    """
    try:
        from enedi_core import compile_authoring as compile_json
    except ImportError as exc:
        raise ProcedureError("COMPILER_UNAVAILABLE: install the Rust authoring module") from exc
    return _call(compile_json, json.dumps(document, allow_nan=False))


def compile_bundle(document: dict) -> dict:
    """Compile a Studio document. The same function Studio calls in-process."""
    try:
        from enedi_core import compile_bundle as compile_json
    except ImportError as exc:
        raise ProcedureError("COMPILER_UNAVAILABLE: install the Rust authoring module") from exc
    return _call(compile_json, json.dumps(document, allow_nan=False))


def host_plan(document: dict) -> dict:
    """Lower a saved document to the plan the host installs.

    An ``authoring_v2`` document keeps the compiler host plan. A version-1
    procedure document, including pool, face, and strike steps, lowers onto
    the plan the executor already runs. A missing or unknown format is the
    same ``UNKNOWN_FORMAT`` diagnostic as ``compile_authoring``.
    """
    try:
        from enedi_core import host_plan as lower
    except ImportError:
        lower = None
    if callable(lower):
        return _call(lower, json.dumps(document, allow_nan=False))
    report = compile_authoring(document)
    diagnostics = list(report.get("diagnostics") or [])
    ruleset = report.get("plan")
    plan = report.get("host")
    if diagnostics or not isinstance(plan, dict):
        return {"ok": False, "plan": None, "ruleset": ruleset, "diagnostics": diagnostics}
    return {"ok": True, "diagnostics": [], "ruleset": ruleset, "plan": plan}


def input_faults(document: dict) -> list:
    """Each number source the author still has to choose or repair."""
    return _call(_input_sources("input_faults"), json.dumps(document, allow_nan=False))


def unplayable(document: dict) -> list:
    """Each step that keeps a player action from ever being offered."""
    return _call(_input_sources("unplayable"), json.dumps(document, allow_nan=False))


def lower_inputs(document: dict) -> dict:
    """Read each player number from its chosen source. An older document is unchanged."""
    if "binding_version" not in document:
        return document
    return _call(_input_sources("lower_inputs"), json.dumps(document, allow_nan=False))


def _input_sources(name: str):
    function = getattr(_core(), name, None)
    if not callable(function):
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the Rust core to check authored actions")
    return function


def import_checks(profile: dict) -> dict:
    """Return a reversible, procedure-only draft without changing the saved profile."""
    try:
        from enedi_core import import_checks as translate
    except ImportError as exc:
        raise ProcedureError("IMPORT_UNAVAILABLE: install the Rust authoring module") from exc
    return _call(translate, json.dumps(profile, allow_nan=False))


def rehearse_authoring(document: dict, case: dict) -> dict:
    """Isolated test only. Never pass seat requests or campaign saves here."""
    try:
        from enedi_core import rehearse_authoring as rehearse
    except ImportError as exc:
        raise ProcedureError("REHEARSAL_UNAVAILABLE: install the Rust authoring module") from exc
    return _call(rehearse, json.dumps(document, allow_nan=False), json.dumps(case, allow_nan=False))


def _core():
    try:
        import enedi_core
    except ImportError as exc:
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: the Rust core is not installed") from exc
    if not rust_available():
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: this core has no executor")
    return enedi_core


def _call(function, *args, **kwargs) -> dict:
    try:
        return json.loads(function(*args, **kwargs))
    except ValueError as exc:
        # The core raises ValueError with the runner's own message.
        raise ProcedureError(str(exc)) from exc


class ExecutorUnavailable(ProcedureError):
    """The Rust core is missing or too old. That is the host's fault, not the player's."""


def host_unavailable(error: BaseException | None) -> bool:
    """True when this refusal began with a missing executor, so the command may be tried again."""
    while error is not None:
        if isinstance(error, ExecutorUnavailable):
            return True
        error = error.__cause__
    return False


class SheetBindingError(ProcedureError):
    """One seat cannot initialise an authored resource from its sheet."""


def split_outputs(document, procedure, outputs) -> dict:
    """The outputs the table may see, those only the acting seat may, and whether dice show."""
    split = getattr(_core(), "split_outputs", None)
    if not callable(split):
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the core for shared receipts")
    return _call(split, json.dumps(
        {"document": document, "procedure": procedure, "outputs": outputs}, allow_nan=False))


def resolve_kernel(spec, action, actor, target, state, roller, *, hold=False, face=None):
    resolve = getattr(_core(), "resolve_kernel", None)
    if not callable(resolve):
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the core for card actions")
    request = dict(spec=spec, action=action, actor=actor, target=target, state=state)
    if face is not None:
        request["face"] = face
    result = _call(resolve, json.dumps(request, allow_nan=False))
    if result.get("status") == "waiting_roll":
        if hold:
            result = dict(result)
            result["request"] = request
            return result
        request["face"] = roller.roll(f"1d{result['sides']}").total
        result = _call(resolve, json.dumps(request, allow_nan=False))
    return result


def resolve_check(spec, actor, inputs, roller, opposition=None, *, hold=False, faces=None, request=None):
    """Supply the requested physical dice. The installed core owns all readings."""
    resolve = getattr(_core(), "resolve_check", None)
    if not callable(resolve):
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the core for pinned checks")
    if request is None:
        request = {"program": spec["program"], "rules": spec["rules"], "sheet": actor.data,
                   "name": actor.name, "inputs": inputs}
        if opposition is not None:
            request["opposition"] = opposition.data
            request["opposition_name"] = opposition.name
    else:
        request = dict(request)
    drawn = list(faces or request.get("faces") or [])
    if drawn:
        request["faces"] = drawn
    for _ in range(101):
        pause = _call(resolve, json.dumps(request, allow_nan=False))
        if pause.get("status") != "waiting_roll":
            return pause
        if hold:
            held = dict(pause)
            held["request"] = request
            held["faces"] = list(drawn)
            return held
        for count, sides, together in pause["draws"]:
            if together:
                drawn.extend(roller.roll(f"{count}d{sides}").dice)
            else:
                drawn.extend(roller.roll(f"1d{sides}").dice[0] for _ in range(count))
        request["faces"] = drawn
    raise ProcedureError("Check exceeded its draw budget")


def sheet_read(resources: dict, data: dict) -> dict:
    """The numbers one sheet gives, and why each of the others cannot be read."""
    project = getattr(_core(), "sheet_read", None)
    if not callable(project):
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the Rust core for sheet bindings")
    try:
        return _call(project, json.dumps(resources, allow_nan=False), json.dumps(data, allow_nan=False))
    except (ProcedureError, ValueError) as exc:
        raise SheetBindingError(str(exc)) from exc


def sheet_write(resources: dict, data: dict, values: dict) -> dict:
    """The sheet fields that one character's finished balances change."""
    keep = getattr(_core(), "sheet_write", None)
    if not callable(keep):
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the Rust core for sheet bindings")
    return _call(keep, *(json.dumps(part, allow_nan=False) for part in (resources, data, values)))


def check(executor: str) -> str:
    if executor not in EXECUTORS:
        raise ProcedureError(f"unknown executor {executor}")
    return executor


def for_new_campaign() -> str:
    """A supported campaign starts on Rust. An older save keeps the pin it already has."""
    if not rust_available():
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: a new campaign needs the Rust core")
    return RUST


def run(executor: str, doc: dict, procedure_id: str, inputs: dict | None = None, *,
        seed: int = 1, force: dict | None = None, revision: str | None = None,
        actor: str = "table", listeners: list | None = None) -> dict:
    """``procedures.run`` on the chosen executor."""
    runner = Runner(_checked(doc, revision), seed=seed, force=force, listeners=listeners)
    return start_runner(executor, runner, procedure_id, inputs, actor=actor)


def start_runner(executor: str, runner: Runner, procedure_id: str, inputs: dict | None = None, *,
                 actor: str = "table") -> dict:
    """``runner.start(...)`` on the chosen executor. The runner is not changed by Rust."""
    if check(executor) == PYTHON:
        require_python_gameplay("procedure")
        return runner.start(procedure_id, inputs or {}, actor=actor)
    core = _core()
    return _call(
        core.start,
        json.dumps(runner.to_dict()),
        procedure_id,
        json.dumps(inputs or {}),
        actor,
        json.dumps(runner.listeners),
        bool(runner.break_after_pay),
    )


def resume(executor: str, session: dict, choice: dict | None = None, *,
           break_after_pay: bool = False) -> dict:
    """``procedures.resume`` on the chosen executor."""
    if check(executor) == PYTHON:
        require_python_gameplay("answer")
        return python_resume(session, choice, break_after_pay=break_after_pay)
    data = session["session"] if (
        isinstance(session, dict) and "document" not in session and "session" in session
    ) else session
    return _call(_core().resume, json.dumps(data), json.dumps(choice), bool(break_after_pay))


def tick(executor: str, session: dict) -> dict:
    """End one turn on the chosen executor. The session keeps the remaining duration."""
    data = _session_body(session)
    if check(executor) == PYTHON:
        require_python_gameplay("turn")
        runner = Runner.from_dict(data)
        runner.tick()
        return runner._result({"status": "completed", "outputs": {}, "id": ""})
    return _call(_core().tick, json.dumps(data))


def apply_command(executor: str, session: dict, command: dict, *, roller=None, drawn=None,
                  hold=False) -> dict:
    """Submit one campaign command: play, answer, cancel, or end_turn.

    When ``roller`` is set, this draws every face the command asks for and
    returns the finished receipt. The table does not interpret the pause.
    ``hold`` returns the first ``waiting_roll`` so the host can persist it.
    """
    command = dict(command or {})
    command.setdefault("schema", COMMAND_SCHEMA)
    if command.get("schema") != COMMAND_SCHEMA:
        raise ProcedureError(f"unsupported command schema {command.get('schema')}")
    kind = str(command.get("type") or "")
    if kind not in ("play", "answer", "cancel", "end_turn"):
        raise ProcedureError(f"unknown command {kind or 'missing'}")
    data = _session_body(session)
    if check(executor) == PYTHON:
        result = _python_command(data, command, kind)
    else:
        result = _call(_core().apply_command, json.dumps(data), json.dumps(command))
        if roller is not None and not result.get("duplicate") and not hold:
            result = _supply_faces(result, roller, command, list(drawn or []))
    result["command"] = kind
    result["ok"] = True
    receipt = result.get("receipt") if isinstance(result.get("receipt"), dict) else {}
    receipt.setdefault("schema", RECEIPT_SCHEMA)
    receipt.setdefault("command", kind)
    receipt.setdefault("status", result.get("status"))
    if command.get("id") and "id" not in receipt:
        receipt["id"] = command["id"]
    result["receipt"] = receipt
    return result


def fingerprint(snapshot: dict) -> dict:
    """The canonical seated state. Tickets and timestamps are already gone."""
    return _call(_core().fingerprint, json.dumps(snapshot, default=str))


def evaluate(session: dict, procedure: str, actor: str = "table") -> dict:
    """The guard and the cost. This does not play, project, or write a log."""
    return _call(_core().evaluate, json.dumps(session, default=str), procedure, actor)


def replay_logged(session: dict, log: dict) -> dict:
    """Replay the commands the executor stored on this session."""
    return _call(
        _core().replay_logged,
        json.dumps(session, default=str),
        json.dumps(log, default=str),
    )


def replay_step(step: dict) -> dict:
    """Divergences for one replayed command."""
    return _call(_core().replay_step, json.dumps(step, default=str))


def replay_close(body: dict) -> dict:
    """The replay verdict, including a changed location or a changed fingerprint."""
    return _call(_core().replay_close, json.dumps(body, default=str))


def compare_state(left: dict, right: dict) -> dict:
    """Whether two seated fingerprints are the same campaign."""
    return _call(
        _core().compare_state,
        json.dumps(left, sort_keys=True, default=str),
        json.dumps(right, sort_keys=True, default=str),
    )


def replay_traverse(steps: list, close: dict) -> dict:
    """Rust owns the action-log walk. The host supplies each apply result."""
    return _call(
        _core().replay_traverse,
        json.dumps(steps, default=str),
        json.dumps(close, default=str),
    )


def persistence_available(path: str | None = None) -> bool:
    """Rust owns file-backed campaign persistence. In-memory uses NativeStore when it is installed."""
    if path in (None, "", ":memory:"):
        return False
    if not rust_available():
        return False
    try:
        import enedi_core
    except ImportError:
        return False
    return callable(getattr(enedi_core, "store_commit_outcome", None))


def store_content_revision(document: dict) -> str:
    return _core().store_content_revision(json.dumps(document, sort_keys=True, default=str))


def store_upsert_scenario_version(
    path: str, scenario_id: str, document: dict, *, source: str = "play", revision: str | None = None,
) -> str:
    return _core().store_upsert_scenario_version(
        path,
        scenario_id,
        json.dumps(document, sort_keys=True, default=str),
        source,
        revision,
    )


def store_load_scenario_version(path: str, revision: str) -> dict | None:
    raw = _core().store_load_scenario_version(path, revision)
    return json.loads(raw)


def store_load_action_log(path: str, campaign_id: str) -> list:
    return json.loads(_core().store_load_action_log(path, campaign_id))


def store_event_rows(path: str, campaign_id: str) -> list:
    return json.loads(_core().store_event_rows(path, campaign_id))


def store_seated_command(path: str, campaign_id: str, command_id: str) -> dict | None:
    return json.loads(_core().store_seated_command(path, campaign_id, command_id))


def store_remember_seated_command(
    path: str, campaign_id: str, command_id: str, kind: str, digest: str, result: dict,
) -> None:
    try:
        _core().store_remember_seated_command(
            path,
            campaign_id,
            command_id,
            kind,
            digest,
            json.dumps(result, sort_keys=True, default=str),
        )
    except ValueError as exc:
        raise ProcedureError(str(exc)) from exc


def store_commit_outcome(
    path: str, campaign: dict, entities: list, spec: dict, receipt: dict,
) -> int:
    try:
        return int(
            _core().store_commit_outcome(
                path,
                json.dumps(campaign, sort_keys=True, default=str),
                json.dumps(entities, sort_keys=True, default=str),
                json.dumps(spec, sort_keys=True, default=str),
                json.dumps(receipt, sort_keys=True, default=str),
            )
        )
    except ValueError as exc:
        raise ProcedureError(str(exc)) from exc


def archive_commit_turn(
    path: str,
    campaign_id: str,
    session_row: dict,
    command_row: dict,
    events: list,
    *,
    pending=None,
    crash: bool = False,
) -> None:
    try:
        _core().archive_commit_turn(
            path,
            campaign_id,
            json.dumps(session_row, sort_keys=True, default=str),
            json.dumps(command_row, sort_keys=True, default=str),
            json.dumps(events, sort_keys=True, default=str),
            None if pending is None else json.dumps(pending, sort_keys=True, default=str),
            bool(crash),
        )
    except ValueError as exc:
        message = str(exc)
        if message == "crash":
            raise ProcedureError("crash") from exc
        raise ProcedureError(message) from exc


def archive_session(path: str, campaign_id: str) -> dict | None:
    return json.loads(_core().archive_session(path, campaign_id))


def archive_command(path: str, campaign_id: str, command_id: str) -> dict | None:
    return json.loads(_core().archive_command(path, campaign_id, command_id))


def archive_put_plan(path: str, published: dict) -> None:
    _core().archive_put_plan(path, json.dumps(published, sort_keys=True, default=str))


def archive_plan_document(path: str, digest: str):
    return json.loads(_core().archive_plan_document(path, digest))


def archive_stored_executor(path: str, campaign_id: str) -> str | None:
    return _core().archive_stored_executor(path, campaign_id)


def archive_acknowledge(path: str, event_id: str, sink: str = "table") -> str:
    return _core().archive_acknowledge(path, event_id, sink)


def archive_counts(path: str) -> dict:
    return json.loads(_core().archive_counts(path))


def offers(view: dict) -> dict:
    """The actions one seat may take. The host supplies the campaign snapshot."""
    return _call(_core().seat_offers, json.dumps(view, allow_nan=False))


def plan_book(book, owners, revision: str) -> dict:
    """The procedures a rule book's typed entries describe."""
    try:
        from enedi_core import plan_book as plan
    except ImportError as exc:
        raise ProcedureError("COMPILER_UNAVAILABLE: install the Rust authoring module") from exc
    book = book if isinstance(book, dict) else {}
    return _call(plan, json.dumps(book, allow_nan=False), json.dumps(sorted(owners)), revision)


def journeys(step: str, document: dict, world: dict | None = None, kit: dict | None = None):
    """Gather, diagnose, or expand the authored journeys. Rust owns each of them."""
    run = getattr(_core(), "author_journeys", None)
    if not callable(run):
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the Rust core for journeys")
    return _call(run, step, json.dumps(document, allow_nan=False),
                 json.dumps(world or {}, allow_nan=False), json.dumps(kit or {}, allow_nan=False))


def _supply_faces(result: dict, roller, command: dict, draws: list) -> dict:
    """Draw the faces a paused command requested, then stamp the finished receipt."""
    for _ in range(100):
        if result.get("status") != "waiting_roll":
            payload = dict(command)
            payload["rolls"] = [{"sides": sides, "faces": list(faces)} for sides, faces in draws]
            return _call(_core().complete_command, json.dumps(result), json.dumps(payload))
        pause = result.get("waiting") or {}
        count = int(pause.get("count") or 0)
        supply = pause.get("supply")
        if isinstance(supply, list) and supply:
            sides = pause.get("tickets")
            project = getattr(_core(), "weighted_faces", None)
            if not callable(project) or not isinstance(sides, int) or sides < 1:
                raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the Rust core for weighted rolls")
            tickets = [roller.roll(f"1d{sides}").total for _ in range(count)]
            faces = _call(project, json.dumps(supply), tickets)
            draws.append((sides, faces))
        else:
            sides = int(pause.get("sides") or 0)
            faces = [roller.roll(f"1d{sides}").total for _ in range(count)]
            draws.append((sides, faces))
        result = resume(RUST, result, {"faces": faces})
    raise ProcedureError("Invalid action dice")


_LAST_ACTION = frozenset({
    "events", "trace", "mutations", "explanation", "projection", "snapshots", "tape", "spent",
})


def _python_command(session: dict, command: dict, kind: str) -> dict:
    """The legacy executor, behind the same four commands."""
    require_python_gameplay(kind)
    if not isinstance(session.get("pause"), dict):
        # As in Rust: what the last action did is not carried into the next one.
        session = {key: row for key, row in session.items() if key not in _LAST_ACTION}
    if kind == "end_turn":
        if isinstance(session.get("pause"), dict):
            raise ProcedureError("Resolve the open choice before the turn ends")
        return tick(PYTHON, session)
    if kind == "play":
        runner = Runner.from_dict(session)
        return runner.start(
            str(command.get("procedure") or ""),
            command.get("inputs") or {},
            actor=str(command.get("actor") or "table"),
        )
    choice = {"option": "cancel"} if kind == "cancel" else (command.get("choice") or {})
    return python_resume(session, choice, break_after_pay=bool(command.get("break_after_pay")))


def _session_body(session: dict) -> dict:
    if isinstance(session, dict) and "document" not in session and isinstance(session.get("session"), dict):
        return session["session"]
    return session
