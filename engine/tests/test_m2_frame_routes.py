"""Shipped Quorum and Relay Compact Frame play on the pinned Rust route."""
from copy import deepcopy
from unittest.mock import patch

import pytest

from dmcore import core_bridge, engines, systems
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.scenario import Scenario
from dmcore.session import execute_action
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
