"""Shipped Quorum and Relay Compact Frame play on the pinned Rust route."""
import base64
import hashlib
import http.cookiejar
import json
import os
import shutil
import signal
import socket
import struct
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

import pytest

from dmcore import core_bridge, engines, kernels, systems
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.scenario import Scenario
from dmcore.provider import SCRIPTED_HOLDING, build_provider
from dmcore.quorum_intent import quorum_actions_from_text, quorum_line_names_move
from dmcore.serve import build_app, describe_result, make_server, player_turn_uses_session
from dmcore.session import Session, execute_action
from dmcore.state import StateStore, pin_declarative_runtime
from tests._util import FakeRoller

SEED = "seed-carrier"
CARRIER = "carrier-lock"
HOLDING = SCRIPTED_HOLDING


def scene(name):
    return {
        "id": "room", "title": "Hall", "ruleset": name, "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "objectives": [{"name": "Lock the Frame"}, {"name": "Keep Drift below 3"}],
        "facts": [
            {"id": SEED, "text": "Carrier locked", "kind": "world"},
            {"id": "secret", "text": "Hidden cache", "kind": "gm_secret", "known_by": ["ada"]},
        ],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "role": "composer", "attention": 5},
            {"id": "bo", "name": "Bo", "hp": 10, "role": "scout", "attention": 5},
        ],
        "quorum": {"ticks": 4, "opacity": 4, "cache": [{"id": "note", "text": "Read this"}]},
    }


def pin_of(campaign):
    runtime = campaign.runtime or {}
    return runtime if runtime.get("kind") == "checks" else runtime.get("check")


def open_table(name, campaign_id, store=None, roller=None):
    campaign = Scenario.from_dict(scene(name)).build_campaign(campaign_id, seed=7)
    if store is not None:
        store.create_campaign(campaign)
    return Engine(campaign, store=store, roller=roller or FakeRoller([6]))


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_new_campaigns_pin_the_frame_program(name):
    campaign = Scenario.from_dict(scene(name)).build_campaign(name)
    pin = pin_of(campaign)
    assert pin["kind"] == "checks" and pin["executor"] == "rust"
    assert pin["spec"]["frame"]["version"] == 1
    assert {move["id"] for move in pin["spec"]["frame"]["moves"]} >= {
        "propose", "cite", "revise", "challenge", "retrieve", "seal", "pass",
    }
    ledger = campaign.entities["__quorum__"].data["ledger"]
    assert [row["id"] for row in ledger] == [SEED]


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_legacy_pins_keep_the_python_frame(name):
    scenario = Scenario.from_dict(scene(name))
    runtime = systems.resolve_runtime(name)
    legacy = (
        pin_declarative_runtime(runtime["spec"], runtime["revision"])
        if runtime["kind"] == "declarative" else {"kind": "legacy"}
    )
    campaign = scenario.build_campaign("old-" + name, pinned_runtime=legacy)
    engine = Engine(campaign, roller=FakeRoller([]))
    assert "frame" not in ((pin_of(campaign) or {}).get("spec") or {})
    with patch("dmcore.frame_play.move", side_effect=AssertionError):
        engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
    assert engine._quorum_state()["frame"][0]["text"] == "Carrier holds"


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_shipped_frame_play_matches_legacy_and_survives_reload(name):
    scenario = Scenario.from_dict(scene(name))
    runtime = systems.resolve_runtime(name)
    legacy = (
        pin_declarative_runtime(runtime["spec"], runtime["revision"])
        if runtime["kind"] == "declarative" else {"kind": "legacy"}
    )
    old = Engine(scenario.build_campaign("old", pinned_runtime=legacy), roller=FakeRoller([]))
    new = Engine(scenario.build_campaign("new"), roller=FakeRoller([]))
    moves = [
        ("ada", "propose", {"text": "Carrier holds", "cites": [SEED]}),
        ("bo", "pass", {}),
        ("ada", "seal", {}),
        ("bo", "seal", {}),
    ]
    for actor, move, kwargs in moves:
        expected = old.quorum_move(actor, move, **kwargs)
        with core_bridge.python_gameplay_disabled(), patch(
            "dmcore.engines.quorum.frame_digest", side_effect=AssertionError,
        ), patch("dmcore.engines.quorum.recount_drift", side_effect=AssertionError), patch(
            "dmcore.engines.quorum.win_predicate", side_effect=AssertionError,
        ), patch("dmcore.engines.quorum.attention_cost", side_effect=AssertionError):
            actual = new.quorum_move(actor, move, **kwargs)
        assert actual["digest"] == new.quorum_snapshot()["digest"]
        assert expected["digest"] == old.quorum_snapshot()["digest"]
        assert bool(actual.get("locked")) is bool(expected.get("locked"))
        assert [row["text"] for row in new._quorum_state()["frame"]] == [
            row["text"] for row in old._quorum_state()["frame"]
        ]
        assert set(new._quorum_state()["seals"]) == set(old._quorum_state()["seals"])
        assert new.campaign.entities["ada"].data["attention"] == old.campaign.entities["ada"].data["attention"]
    assert new.campaign.status == old.campaign.status == "won"
    view = new.quorum_snapshot("ada")
    assert view["locked"] and view["offers"]
    assert all(row["blocked"] for row in view["offers"])

    with StateStore(enable_mirror=False) as store:
        source = scene(name)
        campaign = Scenario.from_dict(source).build_campaign("persist", seed=7)
        campaign.seed = 7
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version("persist", source, source="play")
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller([]))
        store.save(engine.campaign)
        before = deepcopy(engine.campaign.entities)
        with pytest.raises(EngineError, match="empty Frame"):
            execute_action({"type": "seal", "actor": "ada", "command_id": "empty"}, engine)
        assert store.load_campaign("persist").entities == before
        execute_action({"type": "propose", "actor": "ada", "text": "Carrier holds",
                        "cites": [SEED], "command_id": "lodge"}, engine)
        execute_action({"type": "pass", "actor": "bo", "command_id": "hold"}, engine)
        restored = Engine(store.load_campaign("persist"), store=store)
        assert restored._quorum_state()["frame"][0]["cites"] == [SEED]
        replay = replay_playthrough(store, "persist")
        assert replay["ok"], replay


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_retrieve_miss_and_success_stay_on_the_pinned_check(name):
    miss = open_table(name, "miss", roller=FakeRoller([1]))
    hit = open_table(name, "hit", roller=FakeRoller([6]))
    with core_bridge.python_gameplay_disabled(), patch(
        "dmcore.engines.quorum.retrieve", side_effect=AssertionError,
    ):
        failed = miss.quorum_move("ada", "retrieve")
        passed = hit.quorum_move("bo", "retrieve")
    assert failed["check"]["success"] is False
    assert miss._quorum_state()["cache"]
    assert passed["check"]["success"] is True
    assert not hit._quorum_state()["cache"]
    assert any(row["id"] == "note" for row in hit._quorum_state()["ledger"])
    assert miss.campaign.entities["bo"].data["attention"] == 5


def _custom_protocol(tmp_path, monkeypatch, *, retrieve=2, propose=3):
    monkeypatch.setattr(systems, "OVERLAY_DIR", tmp_path / "overlays")
    spec = kernels.protocol_starter()
    protocol = spec["protocol"]
    next(row for row in protocol["moves"] if row["id"] == "propose").update(
        cost={"Attention": propose}, discounts={"scout": 2})
    next(row for row in protocol["moves"] if row["id"] == "retrieve")["cost"]["Attention"] = retrieve
    protocol["win"].update(min_seals=1, max_open_challenges=0)
    protocol["lose"].update(ticks_lte=2, drift_gte=2)
    return systems.save_profile({"name": "Custom Relay", "family": "blank", "kernels": spec})


def test_custom_protocol_overlay_pins_frame_and_keeps_authored_costs(tmp_path, monkeypatch):
    profile = _custom_protocol(tmp_path, monkeypatch)
    overlay = systems._read_overlay(profile["id"])
    assert overlay["check_program"] == "absorb"
    assert overlay["frame_program"] == "frame-v1"
    source = scene(profile["id"])
    source["party"][0].update(role="scout", attention=2)
    source["party"][1].update(role="composer", attention=3)
    campaign = Scenario.from_dict(source).build_campaign("custom")
    pin = pin_of(campaign)
    assert pin["kind"] == "checks" and pin["spec"]["frame"]["ordered_batch"] is True
    retrieve = next(move for move in pin["spec"]["frame"]["moves"] if move["id"] == "retrieve")
    propose = next(move for move in pin["spec"]["frame"]["moves"] if move["id"] == "propose")
    assert retrieve["cost"] == 2 and propose["cost"] == 3
    engine = Engine(campaign, roller=FakeRoller([6]))
    with core_bridge.python_gameplay_disabled(), patch(
        "dmcore.engines.quorum.attention_cost", side_effect=AssertionError,
    ), patch("dmcore.engines.quorum.retrieve", side_effect=AssertionError):
        proposed = engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
        retrieved = engine.quorum_move("bo", "retrieve")
    assert proposed["attention_spent"] == 1
    assert retrieved["check"]["success"] is True
    assert engine.campaign.entities["bo"].data["attention"] == 1


def test_an_older_custom_overlay_without_program_keys_still_pins_new_tables(tmp_path, monkeypatch):
    profile = _custom_protocol(tmp_path, monkeypatch)
    path = systems.OVERLAY_DIR / f"{profile['id']}.json"
    saved = json.loads(path.read_text(encoding="utf-8"))
    saved.pop("check_program")
    saved.pop("frame_program")
    path.write_text(json.dumps(saved), encoding="utf-8")
    campaign = Scenario.from_dict(scene(profile["id"])).build_campaign("legacy-overlay")
    pin = pin_of(campaign)
    assert pin["spec"]["frame"]["version"] == 1
    engine = Engine(campaign, roller=FakeRoller([]))
    with core_bridge.python_gameplay_disabled():
        engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
    assert engine._quorum_state()["frame"][0]["cites"] == [SEED]


def _renamed_protocol(tmp_path, monkeypatch):
    monkeypatch.setattr(systems, "OVERLAY_DIR", tmp_path / "overlays")
    spec = kernels.protocol_starter()
    assert all(row.get("op") for row in spec["protocol"]["moves"])
    for row in spec["protocol"]["moves"]:
        if row["id"] == "propose":
            row["id"] = "lodge"
        elif row["id"] == "seal":
            row["id"] = "bind"
        elif row["id"] == "revise":
            row["id"] = "rewrite"
    return systems.save_profile({"name": "Renamed Relay", "family": "blank", "kernels": spec})


def test_a_renamed_move_plays_from_the_authored_protocol(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    campaign = Scenario.from_dict(scene(profile["id"])).build_campaign("renamed")
    pin = pin_of(campaign)
    moves = {row["id"]: row["op"] for row in pin["spec"]["frame"]["moves"]}
    assert moves["lodge"] == "insert_warrant" and moves["bind"] == "seal_frame"
    assert moves["rewrite"] == "amend_warrant"
    assert "propose" not in moves and "seal" not in moves and "revise" not in moves
    engine = Engine(campaign, roller=FakeRoller([]))
    with core_bridge.python_gameplay_disabled(), patch(
        "dmcore.engines.quorum.attention_cost", side_effect=AssertionError,
    ):
        lodged = execute_action({
            "type": "lodge", "actor": "ada", "text": "Carrier holds", "cites": [SEED],
        }, engine)
        execute_action({"type": "pass", "actor": "bo"}, engine)
        execute_action({"type": "bind", "actor": "ada"}, engine)
        execute_action({"type": "bind", "actor": "bo"}, engine)
    assert lodged["ok"]
    assert engine._quorum_state()["frame"][0]["cites"] == [SEED]
    rewrite_table = Engine(
        Scenario.from_dict(scene(profile["id"])).build_campaign("renamed-rewrite"),
        roller=FakeRoller([]),
    )
    with core_bridge.python_gameplay_disabled():
        rewrite_table.quorum_move("ada", "lodge", text="Carrier holds", cites=[SEED])
        warrant = rewrite_table._quorum_state()["frame"][0]["id"]
        rewrite_table.quorum_move("bo", "challenge", warrant=warrant)
        rewritten = execute_action({
            "type": "rewrite", "actor": "ada", "warrant": warrant, "text": "Carrier still holds",
        }, rewrite_table)
    assert rewritten["ok"]
    assert rewrite_table._quorum_state()["frame"][0]["text"] == "Carrier still holds"
    assert engine.campaign.status == "won"
    with pytest.raises(EngineError, match="Unknown action type"):
        execute_action({"type": "propose", "actor": "ada", "text": "Old name", "cites": [SEED]}, engine)

    source = Scenario.from_dict(scene(profile["id"]))
    seated = Engine(source.build_campaign("renamed-seat"), roller=FakeRoller([]))
    session = Session(source, seated, manual=True)
    turn = session.turn(f"@lodge {SEED} Carrier holds", actor="ada")
    assert not turn.rejections
    assert seated._quorum_state()["frame"][0]["cites"] == [SEED]
    intent = Engine(Scenario.from_dict(scene(profile["id"])).build_campaign("renamed-intent"),
                    roller=FakeRoller([]))
    assert quorum_actions_from_text(
        f"I lodge a warrant citing {SEED}: Carrier holds", intent, "ada",
    )[0]["type"] == "lodge"
    assert quorum_actions_from_text("I propose a warrant citing " + SEED, intent, "ada") == []
    shipped = Engine(Scenario.from_dict(scene("quorum")).build_campaign("shipped-intent"),
                     roller=FakeRoller([]))
    assert quorum_actions_from_text(
        f"I propose a warrant citing {SEED}: Carrier holds", shipped, "ada",
    )[0]["type"] == "propose"
    rewritten = Engine(Scenario.from_dict(scene(profile["id"])).build_campaign("renamed-revise"),
                       roller=FakeRoller([]))
    rewritten.quorum_move("ada", "lodge", text="Carrier holds", cites=[SEED])
    rewritten.quorum_move("bo", "challenge", warrant=rewritten._quorum_state()["frame"][0]["id"])
    assert quorum_actions_from_text(
        f"I rewrite warrant {rewritten._quorum_state()['frame'][0]['id']}: Carrier still holds",
        rewritten, "ada",
    )[0]["type"] == "rewrite"
    assert quorum_actions_from_text("I revise the warrant", rewritten, "ada") == []
    shipped.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
    shipped.quorum_move("bo", "challenge", warrant=shipped._quorum_state()["frame"][0]["id"])
    assert quorum_actions_from_text(
        f"I revise warrant {shipped._quorum_state()['frame'][0]['id']}: Carrier still holds",
        shipped, "ada",
    )[0]["type"] == "revise"


def test_a_players_command_lines_are_talk_even_beside_a_frame_move():
    engine = Engine(Scenario.from_dict(scene("quorum")).build_campaign("player-commands"),
                    roller=FakeRoller([]))
    session = Session(Scenario.from_dict(scene("quorum")), engine, manual=True)
    before = engine.campaign.entities["ada"].hp
    said = session.turn("I pass\n@damage ada 3\n@objective done Free win", actor="ada",
                        commands=False)
    assert said.actions == [] and said.results == [] and said.rejections == []
    assert engine.campaign.entities["ada"].hp == before
    assert "Free win" not in engine.campaign.objectives
    narrated = session.turn("@damage ada 3", actor="ada")
    assert narrated.results and engine.campaign.entities["ada"].hp == before - 3


@pytest.mark.parametrize("talk", [
    "Hold on, what does the signal say?",
    "I skip breakfast",
    "I challenge your reading of the rules",
    "We should amend the plan",
    "I propose we leave",
    "Should we seal the frame?",
    "Can you pass the salt",
    "I seal the letter",
    "I retrieve my coat",
    "I hold the door",
])
def test_ordinary_talk_does_not_spend_a_frame_turn(talk):
    engine = Engine(Scenario.from_dict(scene("quorum")).build_campaign("talk"),
                    roller=FakeRoller([]))
    engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
    assert quorum_actions_from_text(talk, engine, "ada") == []
    assert not quorum_line_names_move(talk, engine)


@pytest.mark.parametrize("line, move", [
    ("I pass", "pass"), ("Pass.", "pass"), ("I hold this turn", "pass"), ("Skip my turn", "pass"),
    ("Seal the Frame", "seal"), ("I'll seal", "seal"), ("I retrieve", "retrieve"),
    ("Pull from the cache", "retrieve"), ("I challenge the warrant", "challenge"),
])
def test_a_line_that_opens_with_a_move_plays_it(line, move):
    engine = Engine(Scenario.from_dict(scene("quorum")).build_campaign("spoken"),
                    roller=FakeRoller([]))
    engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
    assert [row["type"] for row in quorum_actions_from_text(line, engine, "ada")] == [move]


def test_revise_stores_only_the_new_claim():
    engine = Engine(Scenario.from_dict(scene("quorum")).build_campaign("revise-text"),
                    roller=FakeRoller([]))
    engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
    engine.quorum_move("bo", "challenge", warrant=engine._quorum_state()["frame"][0]["id"])
    warrant = engine._quorum_state()["frame"][0]["id"]
    session = Session(Scenario.from_dict(scene("quorum")), engine, manual=True)
    assert quorum_actions_from_text(f"I revise warrant {warrant}", engine, "ada") == []
    turn = session.turn(f"I revise warrant {warrant}: Carrier holds at 19.2 kHz", actor="ada")
    assert not turn.rejections
    row = engine._quorum_state()["frame"][0]
    assert row["text"] == "Carrier holds at 19.2 kHz" and row["cites"] == [SEED]


def test_an_unedited_lodge_line_does_not_write_stub_warrant_text(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    engine = Engine(
        Scenario.from_dict(scene(profile["id"])).build_campaign("stub-lodge"),
        roller=FakeRoller([]),
    )
    stub = "I lodge a warrant on the Frame with cites from the Ledger"
    assert quorum_actions_from_text(stub, engine, "ada") == []
    assert quorum_actions_from_text("I lodge a warrant: ", engine, "ada") == []
    uncited = quorum_actions_from_text(
        "I lodge a warrant: Carrier holds at 19.2 kHz", engine, "ada",
    )
    assert uncited[0]["type"] == "lodge"
    assert uncited[0]["text"] == "Carrier holds at 19.2 kHz"
    assert uncited[0]["cites"] == []
    played = quorum_actions_from_text(
        f"I lodge a warrant citing {SEED}: Carrier holds at 19.2 kHz", engine, "ada",
    )
    assert played[0]["type"] == "lodge"
    assert played[0]["text"] == "Carrier holds at 19.2 kHz"
    assert played[0]["cites"] == [SEED]
    session = Session(Scenario.from_dict(scene(profile["id"])), engine, manual=True)
    refused = session.turn(stub, actor="ada")
    assert refused.rejections
    assert "warrant needs text" in refused.rejections[0]["reason"]
    assert engine._quorum_state()["frame"] == []
    missing = session.turn("I lodge a warrant: Carrier holds at 19.2 kHz", actor="ada")
    assert missing.rejections
    assert "Ledger cite" in missing.rejections[0]["reason"]
    assert "Propose" not in missing.rejections[0]["reason"]
    assert engine._quorum_state()["frame"] == []
    lodged = session.turn(
        f"I lodge a warrant citing {SEED}: Carrier holds at 19.2 kHz", actor="ada",
    )
    assert not lodged.rejections
    assert engine._quorum_state()["frame"][0]["text"] == "Carrier holds at 19.2 kHz"
    assert engine._quorum_state()["frame"][0]["cites"] == [SEED]


def test_a_manual_player_lodge_line_reaches_the_frame(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    path = tmp_path / "lodge.yaml"
    doc = scene(profile["id"])
    doc["party"] = [
        {"id": "pc", "name": "Relay One", "hp": 10, "role": "composer", "attention": 5},
        {"id": "ada", "name": "Ada", "hp": 10, "role": "composer", "attention": 5},
    ]
    path.write_text(json.dumps(doc), encoding="utf-8")
    token = "manual-lodge"
    app = build_app(
        str(path), db=str(tmp_path / "manual.db"), campaign_id="manual-lodge",
        provider=build_provider("scripted"), seed=0, validate=True, force=True,
        manual=True, token=token,
    )
    httpd = make_server(app, "127.0.0.1", 0)
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    port = httpd.server_address[1]
    opener = urllib.request.build_opener(
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()),
    )

    def get(route):
        with opener.open(f"http://127.0.0.1:{port}{route}") as reply:
            body = reply.read()
            if "json" in (reply.headers.get("Content-Type") or ""):
                return reply.status, json.loads(body.decode("utf-8"))
            return reply.status, body

    def post(route, payload):
        request = urllib.request.Request(
            f"http://127.0.0.1:{port}{route}",
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            with opener.open(request) as reply:
                return reply.status, json.loads(reply.read().decode("utf-8"))
        except urllib.error.HTTPError as err:
            return err.code, json.loads(err.read().decode("utf-8"))

    cited = f"I lodge a warrant citing {SEED}: Carrier holds at 19.2 kHz"
    try:
        assert player_turn_uses_session(app, cited, gm_screen=False)
        assert not player_turn_uses_session(app, "The relay hums.", gm_screen=False)
        assert not player_turn_uses_session(app, "@damage pc 1", gm_screen=False)
        code, _ = get(f"/join?k={token}")
        assert code == 200
        code, claimed = post("/api/seats/claim", {"seat": "pc"})
        assert code == 200, claimed
        code, chat = post("/api/turn", {"text": "The relay hums."})
        assert code == 200, chat
        assert chat["quorum"]["frame"] == []
        before = {row["id"]: row.get("hp") for row in chat["party"]}
        for line in ("I pass\n@damage pc 3\n@objective done Free win",
                     "@damage pc 3", "@seal", f"@lodge {SEED} Free claim"):
            code, spoken = post("/api/turn", {"text": line})
            assert code == 200, spoken
            assert {row["id"]: row.get("hp") for row in spoken["party"]} == before
            assert spoken["quorum"]["frame"] == []
            assert spoken["quorum"]["ticks"] == chat["quorum"]["ticks"]
            assert "Free win" not in app.engine.campaign.objectives
        code, refused = post("/api/turn", {"text": "I lodge a warrant: "})
        assert code == 200, refused
        assert refused["quorum"]["frame"] == []
        assert any(
            "warrant needs text" in str(row.get("text") or "").lower()
            for row in refused.get("transcript") or []
        )
        code, uncited = post("/api/turn", {"text": "I lodge a warrant: Carrier holds at 19.2 kHz"})
        assert code == 200, uncited
        assert uncited["quorum"]["frame"] == []
        uncited_text = " ".join(str(row.get("text") or "") for row in uncited.get("transcript") or [])
        assert "Ledger cite" in uncited_text
        assert "Propose needs cites" not in uncited_text
        code, state = post("/api/turn", {"text": cited})
        assert code == 200, state
        assert state["quorum"]["frame"][0]["text"] == "Carrier holds at 19.2 kHz"
        assert state["quorum"]["frame"][0]["cites"] == [SEED]
        transcript = state.get("transcript") or []
        assert any(row.get("role") == "player" and row.get("text") == cited for row in transcript)
        narrative = " ".join(str(row.get("text") or "") for row in transcript)
        assert "Relay One" in narrative
        assert "Carrier holds at 19.2 kHz" in narrative
        assert "(Composer)" in narrative
        assert "(composer)" not in narrative
        assert "pc (composer) plays lodge" not in narrative
        assert "plays lodge" not in narrative
        classic = Path(__file__).resolve().parents[1] / "dmcore" / "web" / "panels" / "quorum.js"
        panel = classic.read_text(encoding="utf-8")
        assert "I ${insert} a warrant: " in panel
        assert "on the Frame with cites from the Ledger" not in panel
        code, served = get("/panels/quorum.js")
        assert code == 200
        served_text = served.decode("utf-8") if isinstance(served, bytes) else str(served)
        assert "I ${insert} a warrant: " in served_text
        assert "on the Frame with cites from the Ledger" not in served_text
        code, classic_page = get(f"/classic?k={token}")
        assert code == 200
        classic_html = classic_page.decode("utf-8") if isinstance(classic_page, bytes) else str(classic_page)
        assert "on the Frame with cites from the Ledger" not in classic_html
    finally:
        httpd.shutdown()
        httpd.server_close()
        app.store.close()


def test_lodge_does_not_auto_cite_seed_ledger_ids(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    engine = Engine(
        Scenario.from_dict(scene(profile["id"])).build_campaign("player-cites"),
        roller=FakeRoller([]),
    )
    unnamed = quorum_actions_from_text(
        "I lodge a warrant: Carrier holds at 19.2 kHz", engine, "ada",
    )
    assert unnamed[0]["cites"] == []
    named = quorum_actions_from_text(
        f"I lodge a warrant citing {SEED}: Carrier holds at 19.2 kHz", engine, "ada",
    )
    assert named[0]["cites"] == [SEED]
    session = Session(Scenario.from_dict(scene(profile["id"])), engine, manual=True)
    refused = session.turn("I lodge a warrant: Carrier holds at 19.2 kHz", actor="ada")
    assert refused.rejections
    assert engine._quorum_state()["frame"] == []
    lodged = session.turn(
        f"I lodge a warrant citing {SEED}: Carrier holds at 19.2 kHz", actor="ada",
    )
    assert not lodged.rejections
    assert engine._quorum_state()["frame"][0]["cites"] == [SEED]
    recorded = next(row for row in lodged.results if row.get("kind") == "quorum_move")
    assert recorded.get("actor_name") == "Ada"
    assert recorded.get("cites") == [SEED] or (recorded.get("warrant") or {}).get("cites") == [SEED]
    line = describe_result(recorded)
    assert "Ada" in line
    assert "Carrier holds at 19.2 kHz" in line
    assert SEED in line
    assert "plays lodge" not in line
    assert "pc (composer)" not in line
    assert "(Composer)" in line
    assert "(composer)" not in line


def test_a_renamed_protocol_without_a_frame_pin_stays_on_python(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    runtime = systems.resolve_runtime(profile["id"])
    legacy = pin_declarative_runtime(runtime["spec"], runtime["revision"])
    campaign = Scenario.from_dict(scene(profile["id"])).build_campaign(
        "old-renamed", pinned_runtime=legacy)
    engine = Engine(campaign, roller=FakeRoller([]))
    assert "frame" not in ((pin_of(campaign) or {}).get("spec") or {})
    with patch("dmcore.frame_play.move", side_effect=AssertionError):
        with pytest.raises(EngineError, match="unknown Quorum move"):
            engine.quorum_move("ada", "lodge", text="Carrier holds", cites=[SEED])
    assert engine._quorum_state()["frame"] == []


def test_a_saved_custom_pin_without_a_frame_program_stays_on_python(tmp_path, monkeypatch):
    profile = _custom_protocol(tmp_path, monkeypatch)
    runtime = systems.resolve_runtime(profile["id"])
    legacy = pin_declarative_runtime(runtime["spec"], runtime["revision"])
    campaign = Scenario.from_dict(scene(profile["id"])).build_campaign(
        "old-custom", pinned_runtime=legacy)
    engine = Engine(campaign, roller=FakeRoller([]))
    assert "frame" not in ((pin_of(campaign) or {}).get("spec") or {})
    with patch("dmcore.frame_play.move", side_effect=AssertionError):
        engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
    assert engine._quorum_state()["frame"][0]["text"] == "Carrier holds"


def _lodge_party():
    return [
        {"id": "pc", "name": "Relay One", "hp": 10, "role": "composer", "attention": 5},
    ]


def _write_lodge_scene(path, ruleset, *, fact_id=SEED):
    doc = scene(ruleset)
    doc["facts"][0]["id"] = fact_id
    doc["facts"][1].pop("known_by", None)
    doc["party"] = _lodge_party()
    path.write_text(json.dumps(doc), encoding="utf-8")
    return doc


def _open_host(path, db, campaign_id, token, *, manual=True, force=True):
    app = build_app(
        str(path), db=str(db), campaign_id=campaign_id,
        provider=build_provider("scripted"), seed=0, validate=True, force=force,
        manual=manual, token=token,
    )
    httpd = make_server(app, "127.0.0.1", 0)
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    return app, httpd, httpd.server_address[1]


def _close_host(app, httpd):
    httpd.shutdown()
    httpd.server_close()
    app.store.close()


def _table_client(port):
    opener = urllib.request.build_opener(
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()),
    )

    def get(route):
        with opener.open(f"http://127.0.0.1:{port}{route}") as reply:
            body = reply.read()
            if "json" in (reply.headers.get("Content-Type") or ""):
                return reply.status, json.loads(body.decode("utf-8"))
            return reply.status, body

    def post(route, payload):
        request = urllib.request.Request(
            f"http://127.0.0.1:{port}{route}",
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            with opener.open(request) as reply:
                return reply.status, json.loads(reply.read().decode("utf-8"))
        except urllib.error.HTTPError as err:
            return err.code, json.loads(err.read().decode("utf-8"))

    return get, post


def _chrome_bin():
    for candidate in (
        os.environ.get("CHROME"),
        "google-chrome",
        "chromium",
        "chromium-browser",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ):
        if not candidate:
            continue
        path = Path(candidate)
        if path.is_file() and os.access(path, os.X_OK):
            return str(path)
        found = shutil.which(candidate)
        if found:
            return found
    raise AssertionError("theater Continue needs Chrome or Chromium to click the desk")


def _stop_chrome(chrome):
    if os.name == "nt":
        # Windows has no process groups to signal. taskkill ends the whole tree.
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(chrome.pid)], capture_output=True)
        chrome.wait(timeout=5)
        return
    try:
        os.killpg(chrome.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        chrome.wait(timeout=5)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(chrome.pid, signal.SIGKILL)
        except ProcessLookupError:
            chrome.kill()
        chrome.wait(timeout=5)


class _Cdp:
    def __init__(self, url):
        from urllib.parse import urlparse
        parsed = urlparse(url)
        self.sock = socket.create_connection((parsed.hostname, parsed.port), timeout=10)
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        path = parsed.path or "/"
        if parsed.query:
            path += "?" + parsed.query
        request = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {parsed.hostname}:{parsed.port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n"
            "\r\n"
        )
        self.sock.sendall(request.encode("ascii"))
        header = b""
        while b"\r\n\r\n" not in header:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise AssertionError("Chrome DevTools closed the handshake")
            header += chunk
        accept = base64.b64encode(hashlib.sha1(
            (key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")
        ).digest()).decode("ascii")
        if accept.encode("ascii") not in header:
            raise AssertionError("Chrome DevTools refused the websocket")
        self._buf = header.split(b"\r\n\r\n", 1)[1]
        self._next = 0

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass

    def _read(self, n):
        while len(self._buf) < n:
            chunk = self.sock.recv(max(4096, n - len(self._buf)))
            if not chunk:
                raise AssertionError("Chrome DevTools closed the socket")
            self._buf += chunk
        out, self._buf = self._buf[:n], self._buf[n:]
        return out

    def _send(self, payload):
        data = payload.encode("utf-8")
        header = bytearray([0x81])
        mask = os.urandom(4)
        n = len(data)
        if n < 126:
            header.append(0x80 | n)
        elif n < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", n))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", n))
        header.extend(mask)
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(data))
        self.sock.sendall(header + masked)

    def _recv(self):
        while True:
            hdr = self._read(2)
            opcode = hdr[0] & 0x0F
            length = hdr[1] & 0x7F
            if length == 126:
                length = struct.unpack("!H", self._read(2))[0]
            elif length == 127:
                length = struct.unpack("!Q", self._read(8))[0]
            if hdr[1] & 0x80:
                mask = self._read(4)
                data = bytes(b ^ mask[i % 4] for i, b in enumerate(self._read(length)))
            else:
                data = self._read(length)
            if opcode == 0x8:
                raise AssertionError("Chrome DevTools closed the page")
            if opcode == 0x9:
                continue
            if opcode in (0x1, 0x2):
                return data.decode("utf-8")

    def call(self, method, **params):
        self._next += 1
        ident = self._next
        self._send(json.dumps({"id": ident, "method": method, "params": params}))
        deadline = time.time() + 20
        while time.time() < deadline:
            message = json.loads(self._recv())
            if message.get("id") == ident:
                if "error" in message:
                    raise AssertionError(f"{method}: {message['error']}")
                return message.get("result") or {}
        raise AssertionError(f"{method} timed out")

    def evaluate(self, expression):
        result = self.call(
            "Runtime.evaluate",
            expression=expression,
            returnByValue=True,
            awaitPromise=True,
        )
        if result.get("exceptionDetails"):
            raise AssertionError(result["exceptionDetails"])
        return (result.get("result") or {}).get("value")


def _wait_js(cdp, expression, timeout=20):
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        last = cdp.evaluate(expression)
        if last:
            return last
        time.sleep(0.2)
    raise AssertionError(f"desk never reached {expression!r}: {last!r}")


def test_a_ledger_id_without_the_seed_prefix_can_be_cited(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    source = scene(profile["id"])
    source["facts"][0]["id"] = CARRIER
    engine = Engine(
        Scenario.from_dict(source).build_campaign("plain-cite"),
        roller=FakeRoller([]),
    )
    assert [row["id"] for row in engine._quorum_state()["ledger"]] == [CARRIER]
    unnamed = quorum_actions_from_text(
        "I lodge a warrant: Carrier holds at 19.2 kHz", engine, "ada",
    )
    assert unnamed[0]["cites"] == []
    named = quorum_actions_from_text(
        f"I lodge a warrant citing {CARRIER}: Carrier holds at 19.2 kHz", engine, "ada",
    )
    assert named[0]["cites"] == [CARRIER]
    session = Session(Scenario.from_dict(source), engine, manual=True)
    refused = session.turn("I lodge a warrant: Carrier holds at 19.2 kHz", actor="ada")
    assert refused.rejections
    assert engine._quorum_state()["frame"] == []
    lodged = session.turn(
        f"I lodge a warrant citing {CARRIER}: Carrier holds at 19.2 kHz", actor="ada",
    )
    assert not lodged.rejections
    assert engine._quorum_state()["frame"][0]["cites"] == [CARRIER]
    line = describe_result(next(row for row in lodged.results if row.get("kind") == "quorum_move"))
    assert CARRIER in line
    assert "(composer)" not in line
    assert "(Composer)" in line


def test_cited_lodge_survives_host_reload(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    path = tmp_path / "lodge.yaml"
    _write_lodge_scene(path, profile["id"])
    db = tmp_path / "reload.db"
    token = "reload-lodge"
    cited = f"I lodge a warrant citing {SEED}: Carrier holds at 19.2 kHz"
    app, httpd, port = _open_host(path, db, "reload-lodge", token, manual=True, force=True)
    get, post = _table_client(port)
    try:
        assert get(f"/join?k={token}")[0] == 200
        assert post("/api/seats/claim", {"seat": "pc"})[0] == 200
        code, state = post("/api/turn", {"text": cited})
        assert code == 200, state
        assert state["quorum"]["frame"][0]["text"] == "Carrier holds at 19.2 kHz"
        assert state["quorum"]["frame"][0]["cites"] == [SEED]
    finally:
        _close_host(app, httpd)

    app, httpd, port = _open_host(path, db, "reload-lodge", token, manual=True, force=False)
    get, post = _table_client(port)
    try:
        assert get(f"/join?k={token}")[0] == 200
        code, state = get("/api/state")
        assert code == 200, state
        assert state["quorum"]["frame"][0]["text"] == "Carrier holds at 19.2 kHz"
        assert state["quorum"]["frame"][0]["cites"] == [SEED]
    finally:
        _close_host(app, httpd)


def test_a_play_table_lodge_does_not_keep_the_holding_line(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    path = tmp_path / "play.yaml"
    _write_lodge_scene(path, profile["id"])
    token = "play-lodge"
    cited = f"I lodge a warrant citing {SEED}: Carrier holds at 19.2 kHz"
    app, httpd, port = _open_host(
        path, tmp_path / "play.db", "play-lodge", token, manual=False, force=True,
    )
    get, post = _table_client(port)
    try:
        assert get(f"/join?k={token}")[0] == 200
        assert post("/api/seats/claim", {"seat": "pc"})[0] == 200
        code, state = post("/api/turn", {"text": cited})
        assert code == 200, state
        assert state["quorum"]["frame"][0]["cites"] == [SEED]
        narrative = " ".join(str(row.get("text") or "") for row in state.get("transcript") or [])
        assert HOLDING not in narrative
        assert "Relay One" in narrative
        assert "(Composer)" in narrative
        assert "(composer)" not in narrative
        code, icon = get("/favicon.ico")
        assert code == 200
        assert b"<svg" in (icon if isinstance(icon, bytes) else icon.encode("utf-8"))
    finally:
        _close_host(app, httpd)


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_cited_lodge_then_seal_locks_the_frame_and_recounts_drift(name):
    engine = open_table(name, "lodge-seal-" + name)
    with core_bridge.python_gameplay_disabled(), patch(
        "dmcore.engines.quorum.frame_digest", side_effect=AssertionError,
    ), patch("dmcore.engines.quorum.recount_drift", side_effect=AssertionError), patch(
        "dmcore.engines.quorum.win_predicate", side_effect=AssertionError,
    ):
        lodged = engine.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
        assert lodged.get("ok", True)
        assert engine._quorum_state()["frame"][0]["cites"] == [SEED]
        closed = engine.quorum_move("bo", "pass")
        assert closed.get("pulse_closed")
        assert engine._quorum_state()["drift"] == 0
        engine.quorum_move("ada", "seal")
        sealed = engine.quorum_move("bo", "seal")
    assert engine.campaign.status == "won"
    assert engine._quorum_state()["locked"]
    view = engine.quorum_snapshot("ada")
    assert view["locked"]
    assert sealed.get("locked") or view["locked"]

    gap = open_table(name, "lodge-gap-" + name)
    with core_bridge.python_gameplay_disabled(), patch(
        "dmcore.engines.quorum.recount_drift", side_effect=AssertionError,
    ):
        gap.quorum_move("ada", "propose", text="Uncited rumour", cites=[], gap=True)
        gap.quorum_move("bo", "pass")
    assert gap._quorum_state()["frame"][0]["gap"] is True
    assert gap._quorum_state()["drift"] == 0

    with StateStore(enable_mirror=False) as store:
        source = scene(name)
        campaign = Scenario.from_dict(source).build_campaign("lodge-persist-" + name, seed=7)
        campaign.seed = 7
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version(
            "lodge-persist-" + name, source, source="play",
        )
        store.create_campaign(campaign)
        seated = Engine(campaign, store=store, roller=FakeRoller([]))
        store.save(seated.campaign)
        with core_bridge.python_gameplay_disabled():
            execute_action({"type": "propose", "actor": "ada", "text": "Carrier holds",
                            "cites": [SEED], "command_id": "lodge"}, seated)
            execute_action({"type": "pass", "actor": "bo", "command_id": "hold"}, seated)
            execute_action({"type": "seal", "actor": "ada", "command_id": "seal-ada"}, seated)
            execute_action({"type": "seal", "actor": "bo", "command_id": "seal-bo"}, seated)
        restored = Engine(store.load_campaign(seated.campaign.id), store=store)
        assert restored._quorum_state()["frame"][0]["cites"] == [SEED]
        assert restored._quorum_state()["locked"]
        assert restored.campaign.status == "won"
        replay = replay_playthrough(store, seated.campaign.id)
        assert replay["ok"], replay


def test_theater_continue_makes_seal_and_pass_reachable(tmp_path, monkeypatch):
    path = tmp_path / "continue.yaml"
    _write_lodge_scene(path, "quorum")
    token = "continue-lodge"
    cited = f"I propose a warrant citing {SEED}: Carrier holds at 19.2 kHz"
    pkg = Path(__file__).resolve().parents[1] / "dmcore" / "web" / "pkg" / "enedi_web.js"
    assert pkg.is_file(), "WASM desk package is missing"
    app, httpd, port = _open_host(
        path, tmp_path / "continue.db", "continue-lodge", token, manual=True, force=True,
    )
    chrome = None
    cdp = None
    user_dir = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
    try:
        sock = socket.socket()
        sock.bind(("127.0.0.1", 0))
        debug_port = sock.getsockname()[1]
        sock.close()
        chrome = subprocess.Popen(
            [
                _chrome_bin(),
                "--headless=new",
                "--disable-gpu",
                "--no-first-run",
                "--no-default-browser-check",
                # The desk scrolls in a short window, and a chip below the fold cannot be hit.
                "--window-size=1280,1024",
                f"--user-data-dir={user_dir.name}",
                f"--remote-debugging-port={debug_port}",
                "about:blank",
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        listing = None
        deadline = time.time() + 15
        while time.time() < deadline:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{debug_port}/json/list") as reply:
                    listing = json.loads(reply.read().decode("utf-8"))
                if listing:
                    break
            except (urllib.error.URLError, TimeoutError, ConnectionError):
                time.sleep(0.2)
        assert listing, "Chrome DevTools did not start"
        page = next(row for row in listing if row.get("type") == "page")
        cdp = _Cdp(page["webSocketDebuggerUrl"])
        cdp.call("Page.enable")
        cdp.call("Runtime.enable")
        cdp.call("Page.navigate", url=f"http://127.0.0.1:{port}/classic?k={token}")
        _wait_js(
            cdp,
            "document.querySelector('[data-suggest=\"I propose a warrant: \"]') !== null "
            "|| [...document.querySelectorAll('button')].some((btn) => "
            "btn.textContent.trim().startsWith('Play as '))",
        )
        cdp.evaluate(
            """
            (() => {
              const play = [...document.querySelectorAll('button')]
                .find((btn) => btn.textContent.trim().startsWith('Play as '));
              if (play) play.click();
              return true;
            })()
            """
        )
        _wait_js(
            cdp,
            "document.querySelector('[data-suggest=\"I propose a warrant: \"]') !== null",
        )
        cdp.evaluate(
            "document.querySelector('[data-suggest=\"I propose a warrant: \"]').click()"
        )
        _wait_js(cdp, "document.getElementById('input').value.indexOf('propose') !== -1")
        cdp.evaluate(
            "document.getElementById('input').value = "
            + json.dumps(cited)
            + "; document.getElementById('commit').click(); true"
        )
        _wait_js(
            cdp,
            "document.getElementById('theater') && "
            "!document.getElementById('theater').classList.contains('hidden')",
        )
        covered = cdp.evaluate(
            """
            (() => {
              const theater = document.getElementById('theater');
              return {
                theater: Boolean(theater && !theater.classList.contains('hidden')),
              };
            })()
            """
        )
        assert covered["theater"] is True
        cdp.evaluate("document.getElementById('theater-ok').click()")
        _wait_js(
            cdp,
            "document.getElementById('theater').classList.contains('hidden')",
        )
        _wait_js(
            cdp,
            "document.body.innerText.indexOf('(Composer)') !== -1 "
            "|| document.body.innerText.indexOf('(composer)') !== -1",
        )
        reachable = cdp.evaluate(
            """
            (() => {
              const chips = [...document.querySelectorAll('button.panel-chip')];
              const seal = chips.find((btn) => btn.textContent.trim() === 'Seal');
              const hold = chips.find((btn) => btn.textContent.trim() === 'Pass');
              const open = (btn) => {
                if (!btn || btn.disabled) return false;
                const box = btn.getBoundingClientRect();
                const hit = document.elementFromPoint(
                  box.left + box.width / 2, box.top + box.height / 2);
                return Boolean(hit && (btn === hit || btn.contains(hit)));
              };
              return {
                theaterHidden: document.getElementById('theater').classList.contains('hidden'),
                seal: open(seal),
                pass: open(hold),
                narrative: document.body.innerText,
              };
            })()
            """
        )
        assert reachable["theaterHidden"] is True
        assert reachable["seal"] is True, reachable
        assert reachable["pass"] is True, reachable
        assert "(composer)" not in reachable["narrative"]
        assert "(Composer)" in reachable["narrative"]
    finally:
        if cdp is not None:
            cdp.close()
        if chrome is not None:
            _stop_chrome(chrome)
        user_dir.cleanup()
        _close_host(app, httpd)


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_frame_drift_changes_after_a_peek_penalty_or_ungrounded_recount(name):
    peeked = open_table(name, "drift-peek-" + name)
    with core_bridge.python_gameplay_disabled(), patch(
        "dmcore.engines.quorum.recount_drift", side_effect=AssertionError,
    ):
        peeked.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
        closed = peeked.quorum_move("bo", "pass")
        assert closed.get("pulse_closed")
        assert peeked._quorum_state()["drift"] == 0
        peeked._quorum_state()["peeked"] = True
        peeked.quorum_move("ada", "pass")
        penalty = peeked.quorum_move("bo", "pass")
    assert penalty.get("pulse_closed")
    assert peeked._quorum_state()["drift"] == 2
    assert penalty.get("drift") == 2

    rumour = open_table(name, "drift-rumour-" + name)
    with core_bridge.python_gameplay_disabled(), patch(
        "dmcore.engines.quorum.recount_drift", side_effect=AssertionError,
    ):
        rumour.quorum_move("ada", "propose", text="Carrier holds", cites=[SEED])
        rumour.quorum_move("bo", "pass")
        assert rumour._quorum_state()["drift"] == 0
        frame = list(rumour._quorum_state()["frame"])
        frame.append({
            "id": "w-rumour", "text": "Uncited rumour", "cites": [], "gap": False,
            "author": "ada",
        })
        rumour._quorum_state()["frame"] = frame
        rumour.quorum_move("ada", "pass")
        recounted = rumour.quorum_move("bo", "pass")
    assert recounted.get("pulse_closed")
    assert rumour._quorum_state()["drift"] == 1
    assert recounted.get("drift") == 1


def test_api_turn_cites_a_ledger_id_without_the_seed_prefix(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    path = tmp_path / "carrier.yaml"
    _write_lodge_scene(path, profile["id"], fact_id=CARRIER)
    token = "carrier-lodge"
    cited = f"I lodge a warrant citing {CARRIER}: Carrier holds at 19.2 kHz"
    app, httpd, port = _open_host(
        path, tmp_path / "carrier.db", "carrier-lodge", token, manual=True, force=True,
    )
    get, post = _table_client(port)
    try:
        assert get(f"/join?k={token}")[0] == 200
        assert post("/api/seats/claim", {"seat": "pc"})[0] == 200
        code, uncited = post("/api/turn", {"text": "I lodge a warrant: Carrier holds at 19.2 kHz"})
        assert code == 200, uncited
        assert uncited["quorum"]["frame"] == []
        code, state = post("/api/turn", {"text": cited})
        assert code == 200, state
        assert state["quorum"]["frame"][0]["text"] == "Carrier holds at 19.2 kHz"
        assert state["quorum"]["frame"][0]["cites"] == [CARRIER]
        assert SEED not in state["quorum"]["frame"][0]["cites"]
    finally:
        _close_host(app, httpd)


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_sealed_frame_survives_http_host_reload(name, tmp_path):
    path = tmp_path / f"{name}-seal.yaml"
    path.write_text(json.dumps(scene(name)), encoding="utf-8")
    db = tmp_path / f"{name}-seal.db"
    token = f"seal-{name}"
    cited = f"I propose a warrant citing {SEED}: Carrier holds at 19.2 kHz"
    app, httpd, port = _open_host(path, db, f"seal-{name}", token, manual=True, force=True)
    ada_get, ada_post = _table_client(port)
    bo_get, bo_post = _table_client(port)
    try:
        assert ada_get(f"/join?k={token}")[0] == 200
        assert bo_get(f"/join?k={token}")[0] == 200
        assert ada_post("/api/seats/claim", {"seat": "ada"})[0] == 200
        assert bo_post("/api/seats/claim", {"seat": "bo"})[0] == 200
        code, lodged = ada_post("/api/turn", {"text": cited})
        assert code == 200, lodged
        assert lodged["quorum"]["frame"][0]["cites"] == [SEED]
        code, held = bo_post("/api/turn", {"text": "I pass"})
        assert code == 200, held
        code, sealed = ada_post("/api/turn", {"text": "I seal the Frame"})
        assert code == 200, sealed
        code, won = bo_post("/api/turn", {"text": "I seal the Frame"})
        assert code == 200, won
        assert won["quorum"]["locked"] is True
        assert won["status"] == "won"
        assert won["quorum"]["frame"][0]["cites"] == [SEED]
    finally:
        _close_host(app, httpd)

    app, httpd, port = _open_host(path, db, f"seal-{name}", token, manual=True, force=False)
    ada_get, ada_post = _table_client(port)
    try:
        assert ada_get(f"/join?k={token}")[0] == 200
        assert ada_post("/api/seats/claim", {"seat": "ada", "resume": True})[0] == 200
        code, state = ada_get("/api/state")
        assert code == 200, state
        assert state["quorum"]["locked"] is True
        assert state["status"] == "won"
        assert state["quorum"]["frame"][0]["cites"] == [SEED]
        assert state["quorum"]["frame"][0]["text"] == "Carrier holds at 19.2 kHz"
    finally:
        _close_host(app, httpd)


def _press(cdp, key, code, vk, text=""):
    payload = {
        "type": "keyDown",
        "key": key,
        "code": code,
        "windowsVirtualKeyCode": vk,
        "nativeVirtualKeyCode": vk,
    }
    if text:
        payload["text"] = text
    cdp.call("Input.dispatchKeyEvent", **payload)
    cdp.call(
        "Input.dispatchKeyEvent",
        type="keyUp",
        key=key,
        code=code,
        windowsVirtualKeyCode=vk,
        nativeVirtualKeyCode=vk,
    )


def _tab_until(cdp, predicate, limit=40):
    for _ in range(limit):
        current = cdp.evaluate(
            """
            (() => {
              const el = document.activeElement;
              if (!el) return {tag: '', id: '', name: '', text: ''};
              const name = el.getAttribute('aria-label')
                || el.getAttribute('title')
                || (el.innerText || '').trim()
                || el.getAttribute('placeholder')
                || '';
              return {tag: el.tagName, id: el.id || '', name, text: (el.innerText || '').trim()};
            })()
            """
        )
        if predicate(current):
            return current
        _press(cdp, "Tab", "Tab", 9)
    raise AssertionError("keyboard never reached the Frame control")


def test_wasm_frame_desk_keyboard_focus_and_accessible_names(tmp_path, monkeypatch):
    path = tmp_path / "a11y.yaml"
    _write_lodge_scene(path, "quorum")
    token = "a11y-lodge"
    cited = f"I propose a warrant citing {SEED}: Carrier holds at 19.2 kHz"
    pkg = Path(__file__).resolve().parents[1] / "dmcore" / "web" / "pkg" / "enedi_web.js"
    assert pkg.is_file(), "WASM desk package is missing"
    app, httpd, port = _open_host(
        path, tmp_path / "a11y.db", "a11y-lodge", token, manual=True, force=True,
    )
    chrome = None
    cdp = None
    user_dir = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
    try:
        sock = socket.socket()
        sock.bind(("127.0.0.1", 0))
        debug_port = sock.getsockname()[1]
        sock.close()
        chrome = subprocess.Popen(
            [
                _chrome_bin(),
                "--headless=new",
                "--disable-gpu",
                "--no-first-run",
                "--no-default-browser-check",
                # The desk scrolls in a short window, and a chip below the fold cannot be hit.
                "--window-size=1280,1024",
                f"--user-data-dir={user_dir.name}",
                f"--remote-debugging-port={debug_port}",
                "about:blank",
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        listing = None
        deadline = time.time() + 15
        while time.time() < deadline:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{debug_port}/json/list") as reply:
                    listing = json.loads(reply.read().decode("utf-8"))
                if listing:
                    break
            except (urllib.error.URLError, TimeoutError, ConnectionError):
                time.sleep(0.2)
        assert listing, "Chrome DevTools did not start"
        page = next(row for row in listing if row.get("type") == "page")
        cdp = _Cdp(page["webSocketDebuggerUrl"])
        cdp.call("Page.enable")
        cdp.call("Runtime.enable")
        cdp.call("Page.navigate", url=f"http://127.0.0.1:{port}/classic?k={token}")
        _wait_js(
            cdp,
            "document.querySelector('[data-suggest=\"I propose a warrant: \"]') !== null "
            "|| [...document.querySelectorAll('button')].some((btn) => "
            "btn.textContent.trim().startsWith('Play as '))",
        )
        cdp.evaluate(
            """
            (() => {
              const play = [...document.querySelectorAll('button')]
                .find((btn) => btn.textContent.trim().startsWith('Play as '));
              if (play) play.click();
              return true;
            })()
            """
        )
        _wait_js(
            cdp,
            "document.querySelector('[data-suggest=\"I propose a warrant: \"]') !== null",
        )
        names = cdp.evaluate(
            """
            (() => {
              const named = (el) => (el && (
                el.getAttribute('aria-label')
                || el.getAttribute('title')
                || (el.innerText || '').trim()
                || el.getAttribute('placeholder')
                || ''
              )) || '';
              const chips = [...document.querySelectorAll('button.panel-chip')];
              const chip = (label) => chips.find((btn) => named(btn) === label);
              return {
                turn: named(document.getElementById('input')),
                send: named(document.getElementById('commit')),
                play: named(document.querySelector('[data-rail="play"]')),
                you: named(document.querySelector('[data-rail="you"]')),
                pack: named(document.querySelector('[data-rail="pack"]')),
                propose: named(chip('Propose')),
                seal: named(chip('Seal')),
                pass: named(chip('Pass')),
              };
            })()
            """
        )
        assert names["turn"] == "Turn", names
        assert names["send"] == "Send", names
        assert names["play"] == "Play", names
        assert names["you"] == "You", names
        assert names["pack"] == "Pack", names
        assert names["propose"] == "Propose", names
        assert names["seal"] == "Seal", names
        assert names["pass"] == "Pass", names
        _tab_until(cdp, lambda row: row["name"] == "Propose")
        _press(cdp, "Enter", "Enter", 13, text="\r")
        _wait_js(cdp, "document.activeElement && document.activeElement.id === 'input'")
        filled = cdp.evaluate("document.getElementById('input').value")
        assert "propose" in filled
        cdp.evaluate(
            "document.getElementById('input').value = " + json.dumps(cited) + "; true"
        )
        cdp.evaluate("document.getElementById('input').focus()")
        _press(cdp, "Enter", "Enter", 13, text="\r")
        _wait_js(
            cdp,
            "document.getElementById('theater') && "
            "!document.getElementById('theater').classList.contains('hidden')",
        )
        theater = cdp.evaluate(
            """
            (() => {
              const theater = document.getElementById('theater');
              const ok = document.getElementById('theater-ok');
              return {
                role: theater.getAttribute('role'),
                modal: theater.getAttribute('aria-modal'),
                name: theater.getAttribute('aria-label'),
                continueName: (ok.getAttribute('aria-label') || ok.innerText || '').trim(),
                focused: document.activeElement && document.activeElement.id,
              };
            })()
            """
        )
        assert theater["role"] == "dialog", theater
        assert theater["modal"] == "true", theater
        assert theater["name"] == "Theater", theater
        assert theater["continueName"] == "Continue", theater
        assert theater["focused"] == "theater-ok", theater
        _press(cdp, "Enter", "Enter", 13, text="\r")
        _wait_js(
            cdp,
            "document.getElementById('theater').classList.contains('hidden')",
        )
        _wait_js(cdp, "document.activeElement && document.activeElement.id === 'input'")
        _tab_until(cdp, lambda row: row["name"] == "Seal")
        seal = cdp.evaluate(
            """
            (() => {
              const chips = [...document.querySelectorAll('button.panel-chip')];
              const seal = chips.find((btn) => (btn.getAttribute('aria-label') || btn.innerText.trim()) === 'Seal');
              const hold = chips.find((btn) => (btn.getAttribute('aria-label') || btn.innerText.trim()) === 'Pass');
              return {
                seal: Boolean(seal && !seal.disabled && document.activeElement === seal),
                pass: Boolean(hold && !hold.disabled),
                passName: hold ? (hold.getAttribute('aria-label') || hold.innerText.trim()) : '',
              };
            })()
            """
        )
        assert seal["seal"] is True, seal
        assert seal["pass"] is True, seal
        assert seal["passName"] == "Pass", seal
    finally:
        if cdp is not None:
            cdp.close()
        if chrome is not None:
            _stop_chrome(chrome)
        user_dir.cleanup()
        _close_host(app, httpd)
