"""Shipped Quorum and Relay Compact Frame play on the pinned Rust route."""
import json
from copy import deepcopy
from unittest.mock import patch

import pytest

from dmcore import core_bridge, engines, kernels, systems
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.scenario import Scenario
from dmcore.provider import build_provider
from dmcore.quorum_intent import quorum_actions_from_text
from dmcore.serve import build_app, player_turn_uses_session
from dmcore.session import Session, execute_action
from dmcore.state import StateStore, pin_declarative_runtime
from tests._util import FakeRoller

SEED = "seed-carrier"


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


def test_an_unedited_lodge_line_does_not_write_stub_warrant_text(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    engine = Engine(
        Scenario.from_dict(scene(profile["id"])).build_campaign("stub-lodge"),
        roller=FakeRoller([]),
    )
    stub = "I lodge a warrant on the Frame with cites from the Ledger"
    assert quorum_actions_from_text(stub, engine, "ada") == []
    assert quorum_actions_from_text("I lodge a warrant: ", engine, "ada") == []
    played = quorum_actions_from_text(
        "I lodge a warrant: Carrier holds at 19.2 kHz", engine, "ada",
    )
    assert played[0]["type"] == "lodge"
    assert played[0]["text"] == "Carrier holds at 19.2 kHz"
    session = Session(Scenario.from_dict(scene(profile["id"])), engine, manual=True)
    refused = session.turn(stub, actor="ada")
    assert refused.rejections
    assert "warrant needs text" in refused.rejections[0]["reason"]
    assert engine._quorum_state()["frame"] == []
    lodged = session.turn("I lodge a warrant: Carrier holds at 19.2 kHz", actor="ada")
    assert not lodged.rejections
    assert engine._quorum_state()["frame"][0]["text"] == "Carrier holds at 19.2 kHz"


def test_a_manual_player_lodge_line_reaches_the_frame(tmp_path, monkeypatch):
    profile = _renamed_protocol(tmp_path, monkeypatch)
    path = tmp_path / "lodge.yaml"
    doc = scene(profile["id"])
    doc["party"] = [
        {"id": "pc", "name": "Relay One", "hp": 10, "role": "composer", "attention": 5},
        {"id": "ada", "name": "Ada", "hp": 10, "role": "composer", "attention": 5},
    ]
    path.write_text(json.dumps(doc), encoding="utf-8")
    app = build_app(
        str(path), db=str(tmp_path / "manual.db"), campaign_id="manual-lodge",
        provider=build_provider("scripted"), seed=0, validate=True, force=True,
        manual=True,
    )
    try:
        assert player_turn_uses_session(
            app, "I lodge a warrant: Carrier holds at 19.2 kHz", gm_screen=False,
        )
        assert not player_turn_uses_session(app, "The relay hums.", gm_screen=False)
        assert not player_turn_uses_session(app, "@damage pc 1", gm_screen=False)
        chat = app.player_message("The relay hums.")
        assert chat["quorum"]["frame"] == []
        refused = app.turn("I lodge a warrant: ")
        assert refused["quorum"]["frame"] == []
        assert any(
            "warrant needs text" in str(row.get("text") or "").lower()
            for row in refused.get("transcript") or []
        )
        state = app.turn("I lodge a warrant: Carrier holds at 19.2 kHz")
        assert state["quorum"]["frame"][0]["text"] == "Carrier holds at 19.2 kHz"
        assert state["quorum"]["frame"][0]["cites"] == [SEED]
        assert any(
            row.get("role") == "player"
            and row.get("text") == "I lodge a warrant: Carrier holds at 19.2 kHz"
            for row in state.get("transcript") or []
        )
    finally:
        app.store.close()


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
