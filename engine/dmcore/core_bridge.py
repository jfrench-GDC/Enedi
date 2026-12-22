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
    """Lower a saved ``authoring_v2`` document to the plan the host installs.

    The Rust compiler report carries that plan. The procedure-only importer is
    not this path. A missing or unknown format is the same ``UNKNOWN_FORMAT``
    diagnostic as ``compile_authoring``.
    """
    report = compile_authoring(document)
    diagnostics = list(report.get("diagnostics") or [])
    ruleset = report.get("plan")
    plan = report.get("host")
    if diagnostics or not isinstance(plan, dict):
        return {"ok": False, "plan": None, "ruleset": ruleset, "diagnostics": diagnostics}
    return {"ok": True, "diagnostics": [], "ruleset": ruleset, "plan": plan}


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


class ExecutorUnavailable(ProcedureError):
    """A missing runtime is retryable after the installation is repaired."""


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


class SheetBindingError(ProcedureError):
    """One seat cannot initialise an authored resource from its sheet."""


def resolve_payment(actor, pool, cost):
    binding = {"kind": "payment", "actor": actor, "spec": {"cost": cost}, "state": pool}
    command = {"type": "play", "actor": actor}
    return apply_command(RUST, {"action_binding": binding}, command)["receipt"]["result"]


def resolve_face_edit(spec, actor, state, inputs, command_id=None):
    binding = {"kind": "face", "actor": actor, "spec": spec, "state": state}
    command = {"type": "play", "actor": actor, "inputs": inputs}
    if command_id:
        command["id"] = command_id
    return apply_command(RUST, {"action_binding": binding}, command)["receipt"]["result"]


def resolve_round_pool(procedure, actor, dice, roller, command_id=None):
    """Submit the pinned procedure with this seat's current authored dice."""
    command = {"type": "play", "procedure": procedure["id"], "actor": actor}
    if command_id:
        command["id"] = command_id
    result = apply_command(
        RUST,
        {"document": {"procedures": [procedure]}, "external_roller": True,
         "dice": {actor: dice}},
        command,
        roller=roller,
    )
    receipt = result["receipt"]
    if result["status"] != "completed" or "shown" not in receipt:
        raise ProcedureError("Round procedure must open a pool")
    return receipt["state"]["pool"][actor], receipt["shown"]


def resolve_kernel(spec, action, actor, target, state, roller, command_id=None):
    binding = {"kind": "pool", "actor": actor, "spec": spec, "state": state}
    command = {"type": "play", "actor": actor, "action": action, "target": target}
    if command_id:
        command["id"] = command_id
    return apply_command(RUST, {"action_binding": binding}, command, roller=roller)["receipt"]["result"]


def resolve_check(spec, actor, inputs, roller, command_id=None, *, target=None, preference=None):
    """The host supplies a trusted campaign snapshot and physical dice."""
    binding = {"kind": "check", "actor": actor.id, "spec": spec, "sheet": actor.data,
               "name": actor.name}
    command = {"type": "play", "actor": actor.id, "inputs": inputs}
    if "payment" in spec:
        binding.update(state=actor.data.get("pool") or {}, context=inputs, target=target)
        command.update(target=target, inputs={"preference": preference})
    if command_id:
        command["id"] = command_id
    return apply_command(RUST, {"action_binding": binding}, command, roller=roller)["receipt"]["result"]


def sheet_seeds(resources: dict, data: dict) -> dict:
    """Resolve the acting seat's declared field bindings in the installed core."""
    project = getattr(_core(), "sheet_seeds", None)
    if not callable(project):
        raise ExecutorUnavailable("EXECUTOR_UNAVAILABLE: rebuild the Rust core for sheet bindings")
    try:
        return _call(project, json.dumps(resources, allow_nan=False), json.dumps(data, allow_nan=False))
    except (ProcedureError, ValueError) as exc:
        raise SheetBindingError(str(exc)) from exc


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


def apply_command(executor: str, session: dict, command: dict, *, roller=None, drawn=None) -> dict:
    """Submit one campaign command: play, answer, cancel, or end_turn.

    When ``roller`` is set, this draws every face the command asks for and
    returns the finished receipt. The table does not interpret the pause.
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
        if roller is not None and not result.get("duplicate"):
            result = _supply_faces(result, roller, command, list(drawn or []), data.get("command_log"))
    result["command"] = kind
    result["ok"] = result.get("status") != "refused"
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


def offers(view: dict) -> dict:
    """The actions one seat may take. The host supplies the campaign snapshot."""
    return _call(_core().seat_offers, json.dumps(view, allow_nan=False))


def _supply_faces(result: dict, roller, command: dict, draws: list, prior_log=None) -> dict:
    """Draw the faces a paused command requested, then stamp the finished receipt."""
    for _ in range(101):
        if result.get("status") != "waiting_roll":
            payload = dict(command)
            payload["rolls"] = [{"sides": sides, "faces": list(faces)} for sides, faces in draws]
            # A resumed runner only serialises gameplay. Give complete_command
            # the original history so it appends this receipt at the next sequence.
            if prior_log:
                result["session"]["command_log"] = prior_log
            finished = _call(_core().complete_command, json.dumps(result), json.dumps(payload))
            finished["session"].pop("command_log", None)
            return finished
        pause = result.get("waiting") or {}
        if "draws" in pause:
            batch = []
            for count, sides, together in pause["draws"]:
                faces = (list(roller.roll(f"{count}d{sides}").dice) if together else
                         [roller.roll(f"1d{sides}").dice[0] for _ in range(count)])
                batch.append({"sides": sides, "faces": faces})
                draws.append((sides, faces))
            result = resume(RUST, result, {"draws": batch})
            continue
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


def _python_command(session: dict, command: dict, kind: str) -> dict:
    """The legacy executor, behind the same four commands."""
    require_python_gameplay(kind)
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
