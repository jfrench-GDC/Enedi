"""The table program's own commands: check, import, demo, print and start."""

import json
import os
import subprocess
import tempfile
import urllib.request
from copy import deepcopy
from pathlib import Path

import pytest
import yaml

from tests.native_table import ENGINE, WRITTEN, Desk, host_program

EMBER = ENGINE / "scenarios" / "ember_hollow.yaml"


def cli(*args, scenario=EMBER) -> subprocess.CompletedProcess:
    env = {**os.environ, "DM_CONTENT": str(ENGINE), "DM_ENGINE_DIR": str(ENGINE),
           "ENEDI_HOST_TOKEN": "a", "ENEDI_GUEST_TOKEN": "b"}
    return subprocess.run([host_program(), "--scenario", str(scenario), *map(str, args)],
                          cwd=ENGINE, env=env, capture_output=True, text=True, timeout=60)


def _reported(scenario: Path) -> list[str]:
    done = cli("--validate", scenario=scenario)
    assert done.returncode == 0, done.stderr
    return sorted(line[4:] for line in done.stdout.splitlines() if line.startswith("  - "))


def _changed(folder: Path, change) -> Path:
    document = deepcopy(yaml.safe_load(EMBER.read_text(encoding="utf-8")))
    change(document)
    path = folder / "ember.yaml"
    path.write_text(yaml.safe_dump(document), encoding="utf-8")
    return path


AIM = "aim 'Learn why the fires died'"
BREAKS = {
    "an empty fight": (
        lambda doc: doc["encounters"][0].update(enemies=[], trigger=None),
        ["warning: encounter 'The Bridge Guard' has no enemies and no trigger"]),
    "a journal entry nothing unlocks": (
        lambda doc: doc.update(journal=[{"id": "a", "text": "A bell."}]),
        ["journal entry 'a' has no unlock trigger"]),
    "an aim that waits on nothing": (
        lambda doc: doc["objectives"][0].update(
            updates=[{"requires_fact": "moon", "description": "x"}, {"description": "y"}]),
        [f"{AIM} has an update missing its fact or wording", f"{AIM} update waits on unknown fact 'moon'"]),
}


@pytest.mark.parametrize("broken", BREAKS)
def test_validate_says_what_is_wrong(tmp_path, broken):
    change, expected = BREAKS[broken]
    assert _reported(_changed(tmp_path, change)) == expected


def test_validate_says_where_a_missing_aim_is_used(tmp_path):
    said = _reported(_changed(tmp_path, lambda doc: doc.update(objectives=[])))
    assert "warning: no objectives defined" in said
    assert "journeys.topics.1.gives.1: The aim this uses is gone." in said


@pytest.mark.parametrize("place", ["nowhere", ""])
def test_validate_refuses_what_the_reader_refuses(tmp_path, place):
    done = cli("--validate", scenario=_changed(tmp_path, lambda doc: doc.update(starting_location=place)))
    assert done.returncode == 1
    assert "/starting_location" in done.stderr


def test_every_shipped_scenario_is_play_ready():
    shipped = [path for path in (ENGINE / "scenarios").glob("*.yaml")
               if "starting_location" in path.read_text(encoding="utf-8")]
    assert len(shipped) > 5
    for path in shipped:
        assert _reported(path) == [], path.name


def test_validate_reads_the_rules_a_table_plays(tmp_path):
    def change(document):
        document["play"]["topics"][0]["gives"] = [{"do": "learn", "fact": "nobody-wrote-this"}]
    assert any("nobody-wrote-this" in line or "fact" in line for line in _reported(_changed(tmp_path, change)))


def test_import_refuses_a_file_that_is_no_scenario(tmp_path):
    assert "Rust import kept 'ember-hollow'." in cli("--import").stdout
    path = tmp_path / "bad.yaml"
    path.write_text("title: No id\nlocations: []\n", encoding="utf-8")
    done = cli("--import", scenario=path)
    assert done.returncode == 1
    assert "Nothing was imported." in done.stderr


def test_the_demo_shows_a_refused_action_and_leaves_no_files():
    kept = {path.name for path in Path(tempfile.gettempdir()).glob("*demo*")}
    done = cli("--demo", "--seed", 1)
    assert done.returncode == 0, done.stderr
    person, model = done.stdout.split("A model runs the table")
    assert "Halven turns the ring over." in person
    # It is offered once, and the rules say why the second time is refused.
    assert person.count("[refused]") == 1
    assert "The path climbs into a cold that has a shape." in model
    # The model walks somewhere no way leads to, and the table does not follow.
    assert "[refused] The GM described a move this table does not allow." in model
    assert not list((ENGINE / "data").glob("demo*"))
    assert {path.name for path in Path(tempfile.gettempdir()).glob("*demo*")} <= kept


def test_a_printed_state_resumes_and_an_unknown_table_is_refused(tmp_path):
    db = tmp_path / "new" / "tables.sqlite"
    first = cli("--print-state", "--campaign", "mine", "--db", db)
    assert first.returncode == 0, first.stderr
    again = cli("--print-state", "--resume", "--campaign", "mine", "--db", db)
    assert json.loads(again.stdout)["campaign_id"] == json.loads(first.stdout)["campaign_id"]
    missing = cli("--print-state", "--resume", "--campaign", "theirs", "--db", db)
    assert missing.returncode == 1
    assert "no saved table is called theirs" in missing.stderr


def test_a_restarted_table_prints_links_that_open_it(tmp_path):
    scenario = tmp_path / "room.yaml"
    scenario.write_text(WRITTEN, encoding="utf-8")
    web = tmp_path / "web"
    web.mkdir()
    (web / "index.html").write_text("<title>desk</title>", encoding="utf-8")
    (web / "app_bg.wasm").write_bytes(b"\0asm")
    env = {**os.environ, "DM_CONTENT": str(ENGINE), "DM_ENGINE_DIR": str(ENGINE), "DM_STUDIO_WEB": str(web)}
    for name in ("ENEDI_HOST_TOKEN", "ENEDI_GUEST_TOKEN"):
        env.pop(name, None)
    invites = []
    for _ in range(2):
        host = subprocess.Popen(
            [host_program(), "--scenario", str(scenario), "--db", str(tmp_path / "table.sqlite"),
             "--bind", "127.0.0.1:0", "--print-links", "--public-url", "https://table.example/"],
            cwd=ENGINE, env=env, stdout=subprocess.PIPE, text=True)
        try:
            lines = []
            while not any("/join?k=" in line for line in lines):
                lines.append(host.stdout.readline())
                assert lines[-1], lines
            gm = next(line.split()[-1] for line in lines if "/gm?k=" in line)
            invite = next(line.split()[-1] for line in lines if "/join?k=" in line)
            assert invite.startswith("https://table.example/join?k=")
            base, token = gm.split("/gm?k=")
            desk = Desk(int(base.rsplit(":", 1)[1]), token, gm=True)
            assert desk.get("/api/state")[0] == 200
            invites.append(invite)
        finally:
            host.terminate()
            host.wait(timeout=10)
            host.stdout.close()
        with pytest.raises(OSError):
            urllib.request.urlopen(base, timeout=5)
    assert invites[0] == invites[1]
