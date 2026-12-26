"""The native host asks this worker to apply catalogue builtins."""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCENARIO = ROOT / "scenarios" / "nightmare_dicebound.yaml"


def _worker(tmp_path: Path) -> subprocess.Popen:
    env = os.environ.copy()
    env["PYTHONPATH"] = str(ROOT)
    env["PYTHONUNBUFFERED"] = "1"
    return subprocess.Popen(
        [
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
            "--reset",
            "--seed",
            "23",
        ],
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
