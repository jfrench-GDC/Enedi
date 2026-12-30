"""What a table's screens ask for and get, from the table program itself."""

import json
import os
import shutil
import sqlite3
import subprocess
from contextlib import closing
from pathlib import Path
from urllib.parse import quote

import pytest

from tests.native_table import ENGINE, GUEST_TOKEN, HOST_TOKEN, Desk, NativeTable

DOCK = (
    "id: dock\ntitle: Dock\nstarting_location: dock\n"
    "locations:\n- id: dock\n  name: Dock\n  description: Wet boards.\n"
    "party:\n- id: ada\n  name: Ada\n- id: bram\n  name: Bram\n"
    "procedures:\n- id: mark\n  player_action: true\n  steps:\n"
    "  - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n"
)
BELL = "nightmare_dicebound.yaml"


@pytest.fixture
def shelf(tmp_path):
    """A shelf of its own, so an edit never reaches the shipped games."""
    content = tmp_path / "content"
    (content / "scenarios").mkdir(parents=True)
    shutil.copytree(ENGINE / "rulesets", content / "rulesets")
    for name in (BELL, "ember_hollow.yaml", "minster_journal.yaml"):
        shutil.copy(ENGINE / "scenarios" / name, content / "scenarios" / name)
    (content / "scenarios" / "dock.yaml").write_text(DOCK, encoding="utf-8")
    return content / "scenarios"


@pytest.fixture
def bell(tmp_path, shelf):
    table = NativeTable(tmp_path, shelf / BELL, shelf.parent)
    yield table
    table.stop()


@pytest.fixture
def copied(tmp_path, shelf):
    """The same game as a copy of the GM's own, which may be edited."""
    file = shelf / "my_bell.yaml"
    text = (shelf / BELL).read_text(encoding="utf-8")
    file.write_text(text.replace("id: minster-requiem\n", "id: my-bell\n", 1).replace("built_in: true\n", "", 1),
                    encoding="utf-8")
    table = NativeTable(tmp_path, file, shelf.parent)
    yield table, file
    table.stop()


def _page(state: dict, page: str) -> dict:
    return {row["title"]: row for row in state["journal_codex"][page]}


def test_the_journal_files_what_the_player_meets_and_marks_what_is_new(bell, shelf):
    player = bell.player("pc")
    state = player.get("/api/state")[1]
    assert set(state["journal_codex"]) == {"scenario", "locations", "evidence", "enemies", "gear"}
    dock = _page(state, "locations")["The Slipway"]
    assert (dock["status"], dock["text"][:16]) == ("new", "Weathered planks")
    assert _page(state, "scenario")["The Slipway"]["status"] == "new"
    assert "Dock Lantern" not in _page(state, "gear")
    assert not state["journal_codex"]["evidence"] and not state["journal_codex"]["enemies"]

    looked = player.post("/api/examine", {"feature": "barrel"})[1]
    barrel = _page(looked, "evidence")["Wax-sealed Barrel"]
    assert barrel["status"] == "new" and "sealed with wax" in barrel["text"]
    taken = player.post("/api/take", {"item": "lantern"})[1]
    assert _page(taken, "gear")["Dock Lantern"]["status"] == "new"
    read = player.post("/api/read", {"item": "jamersons-letter"})[1]
    assert _page(read, "evidence")["Jamerson's Letter"]["text"]

    status, opened = player.post("/api/journal/review", {"id": barrel["id"]})
    assert status == 200, opened
    assert _page(opened, "evidence")["Wax-sealed Barrel"]["status"] == "reviewed"
    assert _page(opened, "locations")["The Slipway"]["status"] == "new"
    assert player.post("/api/journal/review", {"id": "evidence:nothing"})[0] == 400

    walked = player.post("/api/move", {"location": "the-causeway"})[1]
    assert list(_page(walked, "locations")) == ["The Slipway", "The Causeway"]
    bell.stop()
    bell.start(shelf / BELL)
    player.base = f"http://127.0.0.1:{bell.port}"
    again = player.get("/api/state")[1]
    assert _page(again, "evidence")["Wax-sealed Barrel"]["status"] == "reviewed"
    # The GM's screen has no seat, so it has no journal of its own.
    assert not any(bell.gm().get("/api/state")[1]["journal_codex"].values())


def test_a_foe_is_filed_when_it_is_met_and_its_health_when_it_falls(bell):
    player, gm = bell.player("pc"), bell.gm()
    assert "Red Townsman" not in json.dumps(player.get("/api/state")[1])
    status, said = gm.post("/api/gm/act", {"op": "travel", "location": "the-causeway"})
    assert status == 200, said
    status, said = gm.post("/api/gm/act", {"op": "see_enemy", "enemy": "Red Townsman"})
    assert status == 200, said
    foe = _page(player.get("/api/state")[1], "enemies")["Red Townsman"]
    assert foe["status"] == "new" and foe["text"].startswith("One of the townsfolk")
    assert "hp" not in foe and not foe["expansions"]
    player.post("/api/journal/review", {"id": foe["id"]})
    assert _page(player.get("/api/state")[1], "enemies")["Red Townsman"]["status"] == "reviewed"
    assert gm.post("/api/gm/act", {"op": "defeat", "enemy": "Red Townsman"})[0] == 200
    foe = _page(player.get("/api/state")[1], "enemies")["Red Townsman"]
    assert foe["hp"] and foe["status"] == "updated"


def test_a_request_the_table_cannot_do_changes_nothing(bell):
    player = Desk(bell.port, GUEST_TOKEN)
    seat = player.get("/api/state")[1]["seats"][0]["id"]
    for path in ("/api/examine", "/api/move", "/api/journal/review", "/api/turn"):
        assert player.post(path, {"feature": "barrel", "text": "I look."})[0] in (400, 403), path
    assert player.post("/api/seats/claim", {"seat": seat})[0] == 200
    before = player.get("/api/state")[1]
    for path, body in [
        ("/api/take", {}), ("/api/read", {}), ("/api/examine", {}), ("/api/talk", {}), ("/api/move", {}),
        ("/api/take", {"item": "nothing-here"}), ("/api/move", {"location": "nowhere"}),
        ("/api/turn", {}), ("/api/turn", {"text": "x" * 4001}), ("/api/journal/review", {}),
        ("/api/act", {"type": "no-such-act"}), ("/api/character/choose", {"mode": "nobody"}),
        ("/api/no-such-request", {}),
    ]:
        status, reply = player.post(path, body)
        assert status == 400 and reply["error"], (path, reply)
    for path, body in [("/api/scenario", {}), ("/api/scenario/assist", {}), ("/api/invite/rotate", {}),
                       ("/api/launch", {"file": "ember_hollow.yaml"}), ("/api/reset", {}),
                       ("/api/gm/act", {"op": "no-such-op"})]:
        assert player.post(path, body)[0] == 403, path
    after = player.get("/api/state")[1]
    for key in ("pc", "journal_codex", "location", "transcript", "status"):
        assert after[key] == before[key], key


def test_the_gm_edits_the_scenario_and_a_stale_or_broken_edit_is_refused(copied):
    table, file = copied
    gm = table.gm()
    first = gm.get("/api/scenario")[1]
    edited = {**first["document"], "title": "The Bell, Again"}
    kept = file.read_bytes()
    assert gm.post("/api/scenario", {"document": edited, "revision": first["revision"], "dry": True})[1]["ok"]
    assert file.read_bytes() == kept
    status, saved = gm.post("/api/scenario", {"document": edited, "revision": first["revision"]})
    assert status == 200 and saved["revision"] != first["revision"], saved
    assert gm.post("/api/scenario", {"document": edited, "revision": first["revision"]})[0] == 409
    assert gm.get("/api/scenario")[1]["document"]["title"] == "The Bell, Again"

    def assist(*ops, **more):
        return gm.post("/api/scenario/assist", {"ops": list(ops), **more})

    kept = file.read_bytes()
    status, reply = assist({"op": "set", "path": "starting_location", "value": "nowhere"}, commit=True)
    assert status == 400 and "starting_location" in reply["issues"][0] and "nowhere" in reply["issues"][0]
    assert assist({"op": "patch", "collection": "locations", "id": "nowhere", "fields": {}}, commit=True)[0] == 400
    for wrong, why in (({"op": "sing"}, "op 0: unknown op 'sing'"), ("word", "op 0: must be a mapping")):
        said = assist(wrong)[1]
        assert (said["ok"], said["issues"]) == (False, [why])
    assert assist(revision="stale")[0] == 409
    assert assist({"op": "set", "path": "title", "value": "Only asked"})[1]["document"]["title"] == "Only asked"
    assert file.read_bytes() == kept
    fact = {"op": "upsert", "collection": "facts", "id": "bell", "value": {"text": "It is cracked."}}
    mend = {"op": "patch", "collection": "facts", "id": "bell", "fields": {"text": "It is whole."}}
    assert assist(fact, mend, commit=True)[0] == 200
    facts = {row["id"]: row["text"] for row in gm.get("/api/scenario")[1]["document"]["facts"]}
    assert facts["bell"] == "It is whole."
    assert assist({"op": "remove", "collection": "facts", "id": "bell"}, commit=True)[0] == 200
    assert "bell" not in {row["id"] for row in gm.get("/api/scenario")[1]["document"]["facts"]}


def test_a_shipped_game_is_copied_before_it_is_edited(bell, shelf):
    gm = bell.gm()
    now, kept = gm.get("/api/scenario")[1], (shelf / BELL).read_bytes()
    status, said = gm.post("/api/scenario", {"document": now["document"], "revision": now["revision"]})
    assert status == 400 and "make a copy to edit" in said["error"]
    assert (shelf / BELL).read_bytes() == kept


def test_sounds_reach_the_place_that_names_them(copied):
    table, _ = copied
    gm = table.gm()
    assert gm.raw("POST", "/api/audio?name=Slipway%20fog.wav", b"RIFF")[0] == 200
    now = gm.get("/api/scenario")[1]
    dock = next(row for row in now["document"]["locations"] if row["id"] == "the-dock")
    dock.update(ambience="Slipway-fog.wav", ambience_gain=0.66, music="", surface="mud",
                ambience_layers=[{"file": "creak.mp3", "gain": 0.28}])
    for name in ("creak.mp3", "footsteps-mud.mp3"):
        assert gm.raw("POST", f"/api/audio?name={name}", b"ID3")[0] == 200
    assert gm.post("/api/scenario", {"document": now["document"], "revision": now["revision"]})[0] == 200
    place = table.player("pc").get("/api/state")[1]["location"]
    assert place["ambience"] == "/audio/Slipway-fog.wav" and place["ambience_gain"] == 0.66
    assert [(row["url"], row["gain"]) for row in place["ambience_layers"]] == [
        ("/audio/Slipway-fog.wav", 0.66), ("/audio/creak.mp3", 0.28)]
    assert (place["surface"], place["footsteps"]) == ("mud", "/audio/footsteps-mud.mp3")


@pytest.mark.parametrize("kind, folder, good, bad", [
    ("audio", "audio", "fog.ogg", "fog.exe"), ("portraits", "portrait", "quay side.png", "../x.png")])
def test_only_the_gm_adds_a_sound_or_a_portrait(bell, kind, folder, good, bad):
    gm, player, stranger = bell.gm(), Desk(bell.port, GUEST_TOKEN), Desk(bell.port, "wrong")
    assert player.raw("POST", f"/api/{kind}?name={quote(good)}", b"bytes")[0] == 403
    assert gm.raw("POST", f"/api/{kind}?name={quote(good)}", b"")[0] == 400
    if kind == "audio":
        assert gm.raw("POST", f"/api/{kind}?name={quote(bad)}", b"bytes")[0] == 400
    status, _, body = gm.raw("POST", f"/api/{kind}?name={quote(good)}", b"bytes")
    assert status == 200
    kept = quote(json.loads(body)["id"])
    assert player.raw("GET", f"/{folder}/{kept}")[::2] == (200, b"bytes")
    assert stranger.raw("GET", f"/{folder}/{kept}")[0] == 403
    assert stranger.raw("GET", f"/api/{kind}")[0] == 403
    for missing in (f"none{Path(good).suffix}", f"..%2Fsecret{Path(good).suffix}"):
        assert player.raw("GET", f"/{folder}/{missing}")[0] == 404
    assert stranger.raw("GET", "/healthz")[0] == 200


def test_a_freed_seat_and_a_new_invite(bell):
    gm, player = Desk(bell.port, HOST_TOKEN, gm=True), Desk(bell.port, GUEST_TOKEN)
    seat = player.get("/api/state")[1]["seats"][0]["id"]
    other = Desk(bell.port, GUEST_TOKEN)
    assert other.post("/api/seats/release", {"seat": seat})[0] == 403
    assert player.post("/api/seats/claim", {"seat": seat})[0] == 200
    assert other.post("/api/seats/release", {"seat": seat})[0] == 403
    status, freed = gm.post("/api/seats/release", {"seat": seat})
    assert status == 200 and freed["seats"][0]["open"], freed
    assert other.post("/api/seats/claim", {"seat": seat})[0] == 200

    assert other.post("/api/invite/rotate")[0] == 403
    status, rotated = gm.post("/api/invite/rotate")
    assert status == 200 and rotated["guest_token"] in rotated["join_url"]
    # The old link and the desks it opened stop working, and so does the seat claim.
    assert other.get("/api/state")[0] == 403
    held = {cookie.name: cookie.value for cookie in other.jar}
    refused = other.post("/", {"op": "reconnect", "connection_id": held["enedi_conn"],
                               "seat": seat, "claim_id": held["dm_claim"]})[1]
    assert not refused["ok"], refused
    assert Desk(bell.port, GUEST_TOKEN).get("/api/state")[0] == 403
    # The player who opens the new link still holds the seat.
    assert other.open(rotated["guest_token"]) == 200
    status, back = other.get("/api/state")
    assert status == 200 and back.get("seated") is not False, back


def test_a_table_changes_scenario_and_goes_back(bell, shelf):
    """Each scenario keeps its own game, also across a restart."""
    gm = Desk(bell.port, HOST_TOKEN, gm=True)
    gm.post("/api/turn", {"text": "The bell rings once.", "as": "gm"})

    def said(desk: Desk) -> str:
        return json.dumps(desk.get("/api/state")[1]["transcript"])

    assert "rings once" in said(gm)
    for wrong in ("../dock.yaml", "missing.yaml"):
        assert gm.post("/api/launch", {"file": wrong})[0] == 400
    status, library = gm.post("/api/launch", {"file": "dock.yaml"})
    assert status == 200 and library["running_file"] == "dock.yaml", library
    player = Desk(bell.port, GUEST_TOKEN)
    seats = [row["id"] for row in player.get("/api/state")[1]["seats"]]
    assert seats == ["ada", "bram"]
    assert "rings once" not in said(gm)
    assert player.post("/api/seats/claim", {"seat": "ada"})[0] == 200
    gm.post("/api/turn", {"text": "Wet boards creak.", "as": "gm"})
    assert "Wet boards" in said(gm)

    assert gm.post("/api/launch", {"file": "nightmare_dicebound.yaml", "fresh": False})[0] == 200
    assert "rings once" in said(gm)
    # Nobody in this party is Ada, so that player is back in the lobby.
    assert player.get("/api/state")[1]["seated"] is False

    bell.stop()
    bell.start(shelf / "dock.yaml")
    gm = Desk(bell.port, HOST_TOKEN, gm=True)
    assert "Wet boards" in said(gm)
    assert gm.post("/api/reset")[0] == 200
    assert "Wet boards" not in said(gm)
    assert gm.get("/api/library")[1]["running_file"] == "dock.yaml"


def test_requirement_26_an_attached_rules_table_plays_saves_and_restarts_without_python(tmp_path, shelf, monkeypatch):
    """The host decides the play, the GM desk and the save. Nothing calls Python."""
    called = tmp_path / "python-was-called"
    trap = tmp_path / "trap" / "python3"
    trap.parent.mkdir()
    trap.write_text(f"#!/bin/sh\necho \"$@\" >> '{called}'\nexit 1\n", encoding="utf-8")
    trap.chmod(0o755)
    shutil.copy(trap, trap.with_name("python"))
    monkeypatch.setenv("DM_PYTHON", str(trap))
    monkeypatch.setenv("PATH", f"{trap.parent}{os.pathsep}{os.environ['PATH']}")
    table = NativeTable(tmp_path, shelf / "dock.yaml", shelf.parent)
    try:
        gm = Desk(table.port, HOST_TOKEN, gm=True)
        players = {name: Desk(table.port, GUEST_TOKEN) for name in ("ada", "bram")}
        for name, desk in players.items():
            assert desk.post("/api/seats/claim", {"seat": name})[0] == 200
        status, played = players["ada"].post(
            "/api/act", {"type": "play", "procedure": "mark", "command_id": "mark-1"})
        assert status == 200, played
        assert gm.post("/api/gm/act", {"op": "note_save", "title": "Tide", "body": "It turns."})[0] == 200
        assert gm.post("/api/gm/act", {"op": "show", "kind": "title", "title": "Low tide"})[0] == 200
        before = [desk.get("/api/state")[1] for desk in players.values()]
        assert before[1]["shown"]["show"]["title"] == "Low tide"

        table.stop()
        table.start(shelf / "dock.yaml")
        again = {name: Desk(table.port, GUEST_TOKEN) for name in players}
        for name, desk in again.items():
            desk.jar = players[name].jar
            desk.opener = players[name].opener
        after = [desk.get("/api/state")[1] for desk in again.values()]
        for old, new in zip(before, after):
            assert new["seat"] == old["seat"]
            assert new["shown"] == old["shown"]
            assert new["authored"] == old["authored"]
        notes = Desk(table.port, HOST_TOKEN, gm=True).get("/api/gm/world")[1]["desk"]["notes"]
        assert [note["body"] for note in notes] == ["It turns."]
        table.stop()
        assert not called.exists(), called.read_text(encoding="utf-8")

        # A save that was started on the Python rules is refused and kept as it was,
        # and still nothing calls Python.
        old = tmp_path / "native.sqlite"
        with closing(sqlite3.connect(old)) as file:
            file.execute("DELETE FROM session_host")
            row = {"id": "parity", "scenario_id": "dock", "ruleset": "", "created_at": "", "updated_at": "",
                   "current_location": "dock", "procedure_state": json.dumps({"executor": "python"})}
            file.execute(f"INSERT INTO campaigns ({', '.join(row)}) VALUES ({', '.join('?' * len(row))})",
                         tuple(row.values()))
            file.commit()
        kept = old.read_bytes()
        host = subprocess.run(
            [*table.args, "--scenario", str(shelf / "dock.yaml")],
            cwd=ENGINE, env=table.env, capture_output=True, text=True, timeout=60)
        assert host.returncode != 0
        assert "older version of Enedi" in host.stderr
        assert old.read_bytes() == kept
        assert not called.exists(), called.read_text(encoding="utf-8")
    finally:
        if table.proc.poll() is None:
            table.stop()
