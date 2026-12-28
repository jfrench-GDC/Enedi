"""The command line answers through the native host."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
import urllib.request
from copy import deepcopy
from pathlib import Path

import pytest
import yaml

from dmcore.scenario import load_scenario
from dmcore.serve import build_app, native_host_bin

ROOT = Path(__file__).resolve().parents[1]
EMBER = ROOT / "scenarios" / "ember_hollow.yaml"
MINSTER = ROOT / "scenarios" / "nightmare_dicebound.yaml"


@pytest.fixture(autouse=True)
def host():
    assert native_host_bin(), "build enedi_host before this test"


def cli(*args, scenario=EMBER, module="dmcore.cli") -> subprocess.CompletedProcess:
    env = os.environ | {"PYTHONPATH": str(ROOT)}
    return subprocess.run(
        [sys.executable, "-m", module, "--scenario", str(scenario), *map(str, args)],
        cwd=ROOT, env=env, capture_output=True, text=True, timeout=60)


def _reported(scenario: Path) -> list[str]:
    done = cli("--validate", scenario=scenario)
    assert done.returncode == 0, done.stderr
    return sorted(line[4:] for line in done.stdout.splitlines() if line.startswith("  - "))


BREAKS = {
    "an enemy with no health": lambda doc: doc["encounters"][0]["enemies"][0].pop("hp"),
    "an empty fight": lambda doc: doc["encounters"][0].update(enemies=[], trigger=None),
    "a typo in the light": lambda doc: doc["locations"][0].update(environment="foggy"),
    "a clock with no such verb": lambda doc: doc["locations"][0].update(
        clock=[{"do": "explode", "after_round": 0}]),
    "a journal that opens on nothing": lambda doc: doc.update(journal=[
        {"id": "a", "text": "", "unlock": {"on": "enter", "location": "moon"}},
        {"id": "b", "text": "b", "unlock": {"on": "learn", "fact": "x"}, "expands": "z"},
        {"id": "c", "text": "c", "unlock": {"on": "defeat", "enemy": "nobody's"}}]),
    "an aim that waits on nothing": lambda doc: doc["objectives"][0].update(
        updates=[{"requires_fact": "moon", "description": "x"}, {"description": "y"}]),
    "no aims": lambda doc: doc.update(objectives=[]),
}


@pytest.mark.parametrize("broken", BREAKS)
def test_validate_reports_what_the_python_check_did(tmp_path, broken):
    document = deepcopy(yaml.safe_load(EMBER.read_text(encoding="utf-8")))
    BREAKS[broken](document)
    path = tmp_path / "ember.yaml"
    path.write_text(yaml.safe_dump(document), encoding="utf-8")
    expected = sorted(load_scenario(str(path)).validate())
    assert expected
    assert _reported(path) == expected


@pytest.mark.parametrize("change", [
    {"starting_location": "nowhere"}, {"starting_location": ""}])
def test_validate_refuses_what_the_reader_refuses(tmp_path, change):
    path = tmp_path / "ember.yaml"
    path.write_text(yaml.safe_dump(yaml.safe_load(EMBER.read_text(encoding="utf-8")) | change),
                    encoding="utf-8")
    done = cli("--validate", scenario=path)
    assert done.returncode == 1
    assert "/starting_location" in done.stderr


def test_every_shipped_scenario_is_play_ready():
    shipped = [path for path in (ROOT / "scenarios").glob("*.yaml")
               if "starting_location" in path.read_text(encoding="utf-8")]
    assert len(shipped) > 5
    for path in shipped:
        assert sorted(load_scenario(str(path)).validate()) == _reported(path) == []


def test_import_refuses_a_file_that_is_no_scenario(tmp_path):
    assert "Rust import kept 'ember-hollow'." in cli("--rust-import").stdout
    path = tmp_path / "bad.yaml"
    path.write_text("title: No id\nlocations: []\n", encoding="utf-8")
    done = cli("--rust-import", scenario=path)
    assert done.returncode == 1
    assert "Nothing was imported." in done.stderr


def test_the_demo_shows_a_refused_action_and_leaves_no_files(tmp_path):
    done = cli("--demo", "--seed", 1)
    assert done.returncode == 0, done.stderr
    assert "ring: pc → halven." in done.stdout
    # The model asks for the ring again, and the engine refuses.
    model = done.stdout.split("A model runs the table")[1]
    assert "You do not have 'ring'." in model
    assert not list((ROOT / "data").glob("demo*"))


def test_a_printed_state_resumes_and_an_unknown_table_is_refused(tmp_path):
    db = tmp_path / "new" / "tables.sqlite"
    first = cli("--print-state", "--campaign", "mine", "--db", db)
    assert first.returncode == 0, first.stderr
    again = cli("--print-state", "--resume", "mine", "--db", db)
    assert json.loads(again.stdout)["campaign_id"] == json.loads(first.stdout)["campaign_id"]
    missing = cli("--print-state", "--resume", "theirs", "--db", db)
    assert missing.returncode == 1
    assert "no saved table is called theirs" in missing.stderr


def test_a_game_saved_before_the_native_host_goes_on(tmp_path):
    db = tmp_path / "phone.sqlite"
    app = build_app(str(MINSTER), db=str(db), campaign_id="solo", seed=23, reset=True)
    saved = app.engine.campaign.id
    try:
        from dmcore.serve import App
        app.commit_action(App.glance)
        ok, err = app.commit_action(App.take, "lantern")
        assert ok, err
    finally:
        app.store.close()
    done = cli("--print-state", "--resume", "solo", "--db", db, scenario=MINSTER)
    assert done.returncode == 0, done.stderr
    state = json.loads(done.stdout)
    assert state["campaign_id"] == saved
    assert "You take the Dock Lantern." in [row["text"] for row in state["transcript"]]
    # A second start opens the same copy and does not copy again.
    later = json.loads(cli("--print-state", "--resume", "solo", "--db", db,
                           scenario=MINSTER).stdout)
    assert later["campaign_id"] == saved


def test_a_restarted_table_prints_links_that_open_it(tmp_path):
    env = os.environ | {"PYTHONPATH": str(ROOT), "PYTHONUNBUFFERED": "1"}
    invites = []
    for _ in range(2):
        proc = subprocess.Popen(
            [sys.executable, "-m", "dmcore.serve", "--scenario", str(EMBER), "--manual",
             "--db", str(tmp_path / "table.sqlite"), "--host", "127.0.0.1", "--port", "0",
             "--public-url", "https://table.example/"],
            cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True)
        try:
            deadline = time.time() + 30
            lines = []
            while time.time() < deadline and not any("/join?k=" in line for line in lines):
                lines.append(proc.stdout.readline())
            gm = next(line.strip() for line in lines if "/gm?k=" in line)
            invite = next(line.strip() for line in lines if "/join?k=" in line)
            assert invite.startswith("https://table.example/join?k=")
            base, token = gm.split("/gm?k=")
            request = urllib.request.Request(
                f"{base}/api/state", headers={"Cookie": f"dm_token={token}"})
            with urllib.request.urlopen(request, timeout=10) as reply:
                assert reply.status == 200
            invites.append(invite)
        finally:
            proc.terminate()
            proc.wait(timeout=10)
            proc.stdout.close()
    assert invites[0] == invites[1]
