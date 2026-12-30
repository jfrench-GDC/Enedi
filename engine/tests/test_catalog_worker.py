"""The native host asks this worker to apply catalogue builtins."""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCENARIO = ROOT / "tests" / "python_games" / "scenarios" / "nightmare_dicebound.yaml"


def _worker(tmp_path: Path, reset: bool = True) -> subprocess.Popen:
    env = os.environ.copy()
    env["PYTHONPATH"] = str(ROOT)
    env["PYTHONUNBUFFERED"] = "1"
    args = [
        sys.executable,
        "-m",
        "dmcore.serve",
        "--catalog-worker",
        "--scenario",
        str(SCENARIO),
        "--db",
        str(tmp_path / "catalog.sqlite"),
        "--campaign",
        "minster-requiem",
        "--manual",
        "--seed",
        "23",
    ]
    if reset:
        args.append("--reset")
    return subprocess.Popen(
        args,
        cwd=ROOT,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )


def _ask(worker: subprocess.Popen, payload: dict) -> dict:
    assert worker.stdin is not None and worker.stdout is not None
    worker.stdin.write(json.dumps(payload) + "\n")
    worker.stdin.flush()
    line = worker.stdout.readline()
    assert line, worker.stderr.read() if worker.stderr else "worker stopped"
    return json.loads(line)


def test_catalog_worker_glance_take_and_a_refused_strike_leave_the_save(tmp_path):
    worker = _worker(tmp_path)
    try:
        ready = worker.stdout.readline() if worker.stdout else ""
        assert "enedi-catalog-worker ready" in ready
        kept = _ask(
            worker,
            {
                "method": "POST",
                "path": "/api/character",
                "seat": "pc",
                "gm": True,
                "body": {"skip": True, "hp": 15, "sanity": 10},
            },
        )
        assert kept["status"] == 200, kept
        glanced = _ask(
            worker,
            {"method": "POST", "path": "/api/glance", "seat": "pc", "gm": True, "body": {}},
        )
        assert glanced["status"] == 200, glanced
        assert any(row.get("id") == "lantern" for row in glanced["body"].get("ground") or [])
        taken = _ask(
            worker,
            {
                "method": "POST",
                "path": "/api/take",
                "seat": "pc",
                "gm": True,
                "body": {"item": "lantern"},
            },
        )
        assert taken["status"] == 200, taken
        hands = taken["body"].get("pc", {}).get("hands") or []
        inventory = taken["body"].get("pc", {}).get("inventory") or []
        held = [row.get("id") if isinstance(row, dict) else row for row in hands + inventory]
        assert "lantern" in held, taken
        refused = _ask(
            worker,
            {
                "method": "POST",
                "path": "/api/strike",
                "seat": "pc",
                "gm": True,
                "body": {"target": "nobody", "attribute": "Brawn"},
            },
        )
        assert refused["status"] == 400, refused
        again = _ask(
            worker,
            {"method": "GET", "path": "/api/state", "seat": "pc", "gm": True},
        )
        held_after = [
            row.get("id") if isinstance(row, dict) else row
            for row in (again["body"].get("pc", {}).get("hands") or [])
            + (again["body"].get("pc", {}).get("inventory") or [])
        ]
        assert "lantern" in held_after, again
    finally:
        if worker.stdin:
            worker.stdin.write(json.dumps({"op": "shutdown"}) + "\n")
            worker.stdin.flush()
        worker.kill()
        worker.wait(timeout=5)


def _held(state: dict) -> list:
    pc = state.get("pc") or {}
    rows = list(pc.get("hands") or []) + list(pc.get("inventory") or [])
    return [row.get("id") if isinstance(row, dict) else row for row in rows]


def _townsman(state: dict) -> dict | None:
    for row in state.get("enemies") or []:
        if isinstance(row, dict) and row.get("name") == "Red Townsman":
            return row
    return None


def _stop(worker: subprocess.Popen) -> None:
    if worker.poll() is not None:
        return
    if worker.stdin:
        try:
            worker.stdin.write(json.dumps({"op": "shutdown"}) + "\n")
            worker.stdin.flush()
        except BrokenPipeError:
            pass
    try:
        worker.wait(timeout=5)
        return
    except subprocess.TimeoutExpired:
        worker.kill()
        worker.wait(timeout=5)


def test_catalog_worker_exits_0_on_the_shutdown_opcode(tmp_path):
    worker = _worker(tmp_path)
    try:
        ready = worker.stdout.readline() if worker.stdout else ""
        assert "enedi-catalog-worker ready" in ready
        assert worker.stdin is not None
        worker.stdin.write(json.dumps({"op": "shutdown"}) + "\n")
        worker.stdin.flush()
        code = worker.wait(timeout=5)
        err = worker.stderr.read() if worker.stderr else ""
        assert code == 0, err
        assert "BrokenPipeError" not in err, err
    finally:
        if worker.poll() is None:
            worker.kill()
            worker.wait(timeout=5)


def test_catalog_worker_exits_cleanly_when_the_reply_pipe_closes(tmp_path):
    worker = _worker(tmp_path)
    try:
        ready = worker.stdout.readline() if worker.stdout else ""
        assert "enedi-catalog-worker ready" in ready
        assert worker.stdout is not None and worker.stdin is not None
        worker.stdout.close()
        worker.stdin.write(
            json.dumps({"method": "GET", "path": "/api/state", "seat": "pc", "gm": True}) + "\n"
        )
        worker.stdin.flush()
        code = worker.wait(timeout=5)
        err = worker.stderr.read() if worker.stderr else ""
        assert code == 0, err
        assert "BrokenPipeError" not in err, err
    finally:
        if worker.poll() is None:
            worker.kill()
            worker.wait(timeout=5)


def test_catalog_worker_gm_act_keeps_a_secret_across_restart(tmp_path):
    secret = "the tide covers a locked chest"
    worker = _worker(tmp_path)
    try:
        ready = worker.stdout.readline() if worker.stdout else ""
        assert "enedi-catalog-worker ready" in ready
        noted = _ask(
            worker,
            {
                "method": "POST",
                "path": "/api/gm/act",
                "seat": "",
                "gm": True,
                "body": {"op": "add_fact", "text": secret, "secret": True, "reveal": False},
            },
        )
        assert noted["status"] == 200, noted
        world = _ask(worker, {"method": "GET", "path": "/api/gm/world", "seat": "", "gm": True})
        assert world["status"] == 200, world
        texts = [row.get("text") for row in world["body"].get("facts") or [] if isinstance(row, dict)]
        assert secret in texts, world
        player = _ask(worker, {"method": "GET", "path": "/api/state", "seat": "pc", "gm": False})
        assert player["status"] == 200, player
        assert secret not in json.dumps(player["body"]), player
        refused = _ask(
            worker,
            {
                "method": "POST",
                "path": "/api/gm/act",
                "seat": "pc",
                "gm": False,
                "body": {"op": "add_fact", "text": secret, "secret": True, "reveal": False},
            },
        )
        assert refused["status"] == 403, refused
    finally:
        _stop(worker)

    resumed = _worker(tmp_path, reset=False)
    try:
        ready = resumed.stdout.readline() if resumed.stdout else ""
        assert "enedi-catalog-worker ready" in ready
        world = _ask(resumed, {"method": "GET", "path": "/api/gm/world", "seat": "", "gm": True})
        texts = [row.get("text") for row in world["body"].get("facts") or [] if isinstance(row, dict)]
        assert secret in texts, world
        player = _ask(resumed, {"method": "GET", "path": "/api/state", "seat": "pc", "gm": False})
        assert secret not in json.dumps(player["body"]), player
    finally:
        _stop(resumed)


def _continue(process: subprocess.Popen, reply: dict) -> dict:
    """Press Continue for each roll the command stops on."""
    while reply["status"] == 200 and reply["body"].get("roll_continue"):
        reply = _ask(process, {"method": "POST", "path": "/api/act", "seat": "pc", "gm": True,
                               "body": {"type": "continue_roll"}})
    return reply


def test_catalog_worker_strikes_a_real_foe_and_keeps_it_across_restart(tmp_path):
    worker = _worker(tmp_path)
    try:
        ready = worker.stdout.readline() if worker.stdout else ""
        assert "enedi-catalog-worker ready" in ready
        kept = _ask(
            worker,
            {
                "method": "POST",
                "path": "/api/character",
                "seat": "pc",
                "gm": True,
                "body": {"skip": True, "hp": 15, "sanity": 10},
            },
        )
        assert kept["status"] == 200, kept
        glanced = _ask(
            worker,
            {"method": "POST", "path": "/api/glance", "seat": "pc", "gm": True, "body": {}},
        )
        assert glanced["status"] == 200, glanced
        taken = _ask(
            worker,
            {
                "method": "POST",
                "path": "/api/take",
                "seat": "pc",
                "gm": True,
                "body": {"item": "lantern"},
            },
        )
        assert taken["status"] == 200, taken
        assert "lantern" in _held(taken["body"]), taken
        foe = None
        for _ in range(8):
            rounded = _continue(worker, _ask(
                worker,
                {"method": "POST", "path": "/api/round", "seat": "pc", "gm": True, "body": {}},
            ))
            assert rounded["status"] == 200, rounded
            foe = _townsman(rounded["body"])
            if foe:
                break
        assert foe is not None, "Red Townsman did not appear after eight rounds"
        before = foe.get("hp", foe.get("hit_points"))
        struck = _continue(worker, _ask(
            worker,
            {
                "method": "POST",
                "path": "/api/strike",
                "seat": "pc",
                "gm": True,
                "body": {"target": foe["id"], "attribute": "Brawn"},
            },
        ))
        assert struck["status"] == 200, struck
        after_state = _ask(
            worker,
            {"method": "GET", "path": "/api/state", "seat": "pc", "gm": True},
        )
        wounded = _townsman(after_state["body"])
        assert wounded is not None, after_state
        wounded_hp = wounded.get("hp", wounded.get("hit_points"))
        assert wounded_hp is not None
        assert before is not None, foe
        assert wounded_hp < before, (
            f"a strike must wound Red Townsman: before {before}, after {wounded_hp}, {after_state}"
        )
    finally:
        _stop(worker)

    resumed = _worker(tmp_path, reset=False)
    try:
        ready = resumed.stdout.readline() if resumed.stdout else ""
        assert "enedi-catalog-worker ready" in ready
        state = _ask(
            resumed,
            {"method": "GET", "path": "/api/state", "seat": "pc", "gm": True},
        )
        assert state["status"] == 200, state
        assert "lantern" in _held(state["body"]), state
        kept_foe = _townsman(state["body"])
        assert kept_foe is not None, state
        assert kept_foe.get("hp", kept_foe.get("hit_points")) == wounded_hp, state
    finally:
        _stop(resumed)
