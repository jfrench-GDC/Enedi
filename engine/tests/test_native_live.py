"""The live CLI and server start the native host when that binary is built."""

from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parent
HOST = REPO / "core" / "target" / "debug" / "enedi_host"


def _host_ready() -> bool:
    return HOST.is_file()


def _scenario(tmp_path: Path) -> Path:
    path = tmp_path / "dock.yaml"
    path.write_text(
        "id: dock\ntitle: Dock\nstarting_location: dock\n"
        "party:\n- id: ada\n- id: bram\n"
        "procedures:\n- id: mark\n  player_action: true\n  steps:\n"
        "  - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n",
        encoding="utf-8",
    )
    return path


def _wait_join(proc: subprocess.Popen, timeout: float = 20) -> str:
    assert proc.stdout is not None
    deadline = time.time() + timeout
    lines = []
    saw_host = False
    while time.time() < deadline:
        line = proc.stdout.readline()
        if not line and proc.poll() is not None:
            raise AssertionError("live start stopped:\n" + "".join(lines) + (proc.stdout.read() or ""))
        lines.append(line)
        if line.startswith("enedi-host "):
            saw_host = True
        if "/join?k=" in line:
            assert saw_host, "live start printed a join link before enedi-host:\n" + "".join(lines)
            return line.strip().split()[-1]
    raise AssertionError("live start printed no join link:\n" + "".join(lines))


def _child_commands(pid: int) -> str:
    # macOS has no --ppid, so read every process and keep this one's children.
    rows = subprocess.check_output(["ps", "-A", "-o", "ppid=,args="], text=True).splitlines()
    split = [row.strip().partition(" ") for row in rows]
    return "\n".join(args for parent, _, args in split if parent == str(pid))


def _assert_child_is_enedi_host(proc: subprocess.Popen) -> None:
    children = _child_commands(proc.pid)
    assert "enedi_host" in children, children
    assert "dmcore.serve" not in children, children
    assert "DungeonMaster" not in children, children


def test_the_live_server_starts_the_native_host_for_a_procedure_table(tmp_path):
    if not _host_ready():
        raise AssertionError("build enedi_host before this test")
    env = os.environ.copy()
    env["ENEDI_HOST"] = str(HOST)
    env["PYTHONPATH"] = str(ROOT)
    env["PYTHONUNBUFFERED"] = "1"
    proc = subprocess.Popen(
        [
            sys.executable,
            "-u",
            "-m",
            "dmcore.serve",
            "--scenario",
            str(_scenario(tmp_path)),
            "--db",
            str(tmp_path / "live.sqlite"),
            "--campaign",
            "dock",
            "--host",
            "127.0.0.1",
            "--port",
            "0",
            "--manual",
            "--reset",
        ],
        cwd=ROOT,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        start_new_session=True,
    )
    try:
        join = _wait_join(proc)
        assert "/join?k=" in join, join
        _assert_child_is_enedi_host(proc)
        with urllib.request.urlopen(join, timeout=10) as response:
            page = response.read().decode("utf-8", "replace")
        assert response.status == 200
        assert "Sign in to play" not in page
    finally:
        _stop(proc)


def test_the_live_server_starts_the_native_host_for_a_catalogue_table(tmp_path):
    if not _host_ready():
        raise AssertionError("build enedi_host before this test")
    env = os.environ.copy()
    env["ENEDI_HOST"] = str(HOST)
    env["PYTHONPATH"] = str(ROOT)
    env["PYTHONUNBUFFERED"] = "1"
    proc = subprocess.Popen(
        [
            sys.executable,
            "-u",
            "-m",
            "dmcore.serve",
            "--scenario",
            str(ROOT / "scenarios" / "nightmare_dicebound.yaml"),
            "--db",
            str(tmp_path / "catalog-live.sqlite"),
            "--campaign",
            "minster-requiem",
            "--host",
            "127.0.0.1",
            "--port",
            "0",
            "--manual",
            "--reset",
            "--seed",
            "23",
        ],
        cwd=ROOT,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        start_new_session=True,
    )
    try:
        join = _wait_join(proc, timeout=30)
        assert "/join?k=" in join, join
        _assert_child_is_enedi_host(proc)
        with urllib.request.urlopen(join, timeout=10) as response:
            page = response.read().decode("utf-8", "replace")
        assert response.status == 200
        assert "Sign in to play" not in page
    finally:
        _stop(proc)


def test_a_catalogue_table_goes_on_after_its_worker_stops(tmp_path):
    if not _host_ready():
        raise AssertionError("build enedi_host before this test")
    # Only a built-in game whose book was edited still needs the worker.
    content = tmp_path / "content"
    (content / "rulesets").mkdir(parents=True)
    (content / "rulesets" / "dicebound.json").write_text("{}", encoding="utf-8")
    env = os.environ.copy()
    env.update(ENEDI_HOST_TOKEN="hosttok", ENEDI_GUEST_TOKEN="guesttok",
               DM_PYTHON=sys.executable, DM_ENGINE_DIR=str(ROOT),
               DM_CONTENT=str(content))
    env.pop("DM_PROVIDER", None)
    proc = subprocess.Popen(
        [str(HOST), "--db", str(tmp_path / "t.sqlite"), "--campaign", "t",
         "--scenario", str(ROOT / "scenarios" / "nightmare_dicebound.yaml")],
        env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
        start_new_session=True,
    )

    def world() -> dict:
        request = urllib.request.Request(base + "/api/gm/world", headers={"Cookie": "dm_token=hosttok"})
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.loads(response.read())

    def workers() -> list[int]:
        rows = subprocess.check_output(["ps", "-A", "-o", "pid=,ppid="], text=True).splitlines()
        return [int(pid) for pid, parent in map(str.split, rows) if int(parent) == proc.pid]

    try:
        base = "http://" + proc.stdout.readline().split()[1]
        before = world()
        first = workers()
        assert len(first) == 1
        os.kill(first[0], signal.SIGKILL)
        after = world()
        assert after["scenario"] == before["scenario"]
        assert len(workers()) == 1 and workers() != first
    finally:
        _stop(proc)


def test_the_cli_starts_the_native_host_instead_of_the_python_loop(tmp_path):
    if not _host_ready():
        raise AssertionError("build enedi_host before this test")
    env = os.environ.copy()
    env["ENEDI_HOST"] = str(HOST)
    env["PYTHONPATH"] = str(ROOT)
    env["PYTHONUNBUFFERED"] = "1"
    proc = subprocess.Popen(
        [
            sys.executable,
            "-u",
            "-m",
            "dmcore.cli",
            "--scenario",
            str(_scenario(tmp_path)),
            "--db",
            str(tmp_path / "cli.sqlite"),
            "--campaign",
            "cli-dock",
            "--manual",
        ],
        cwd=ROOT,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        start_new_session=True,
    )
    try:
        join = _wait_join(proc)
        assert "/join?k=" in join, join
        _assert_child_is_enedi_host(proc)
        with urllib.request.urlopen(join, timeout=10) as response:
            assert response.status == 200
        state_url = join.split("/join", 1)[0] + "/api/state"
        request = urllib.request.Request(state_url, headers={"Cookie": "dm_token=" + join.split("k=", 1)[1]})
        with urllib.request.urlopen(request, timeout=10) as response:
            body = json.loads(response.read())
        assert body.get("seats") or body.get("party") or body.get("ok") is True
    finally:
        _stop(proc)


def test_live_serve_refuses_when_the_native_host_is_missing(monkeypatch, tmp_path, capsys):
    from dmcore import serve

    monkeypatch.setattr(serve, "native_host_bin", lambda: None)
    code = serve.main(
        [
            "--scenario",
            str(_scenario(tmp_path)),
            "--db",
            str(tmp_path / "missing.sqlite"),
            "--campaign",
            "dock",
            "--reset",
        ]
    )
    assert code == 1
    assert "build enedi_host before starting a live table" in capsys.readouterr().err


def test_live_cli_refuses_when_the_native_host_is_missing(monkeypatch, tmp_path, capsys):
    from dmcore import cli
    from dmcore import serve

    monkeypatch.setattr(serve, "native_host_bin", lambda: None)
    code = cli.main(
        [
            "--scenario",
            str(_scenario(tmp_path)),
            "--db",
            str(tmp_path / "cli-missing.sqlite"),
            "--campaign",
            "cli-dock",
        ]
    )
    assert code == 1
    assert "build enedi_host before starting a live table" in capsys.readouterr().err


def _stop(proc: subprocess.Popen) -> None:
    if proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, 15)
    except ProcessLookupError:
        proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, 9)
        except ProcessLookupError:
            proc.kill()
        proc.wait(timeout=5)
