"""Requirement 15 gaps: simultaneous seats, family timing, and direct calls.

A parked face stays parked. The original command identity finishes the draw.
A refused action leaves the campaign unchanged. Historical pins stay on their
saved runtime.
"""
from copy import deepcopy
from unittest.mock import patch

import pytest

from dmcore import core_bridge, procedures
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from tests._util import FakeRoller
from tests.test_dicebound import dock, townsman_here
from tests.test_m2_check_programs import CASES, MODES, scene


def _store_campaign(store, name, source, seed):
    campaign = Scenario.from_dict(source).build_campaign(name, seed=seed)
    campaign.seed = seed
    campaign.deterministic = True
    campaign.play_source = "human"
    campaign.scenario_revision = store.upsert_scenario_version(name, source, source="play")
    store.create_campaign(campaign)
    return Engine(campaign, store=store, roller=Roller(seed=seed))


@pytest.mark.parametrize("name", MODES)
def test_requirement_15_direct_system_check_parks_each_family(name, tmp_path):
    seed, dc = CASES[name][0]
    source = scene(name)
    path = tmp_path / f"{name}.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine = _store_campaign(store, name, source, seed)
            store.save(engine.campaign)
            before = deepcopy(store.load_campaign(name).entities)
            with pytest.raises(EngineError):
                engine.system_check("absent", "Test", dc=dc, command_id="refusal")
            assert store.load_campaign(name).entities == before
            interrupted = False
            try:
                with patch.object(engine.roller, "roll", side_effect=InterruptedError):
                    engine.system_check("ada", "Test", dc=dc, command_id="direct-check")
            except InterruptedError:
                interrupted = True
            saved = store.load_campaign(name)
            pending = (saved.procedure_state or {}).get("pending") or {}
            if interrupted:
                assert pending.get("kind") == "waiting_roll"
                assert pending.get("spec", {}).get("command_id") == "direct-check"
                assert saved.entities == before
                assert not saved.roll_log
            else:
                # Amber compares ranks and asks for no physical face. The seated
                # command still owns the identity, and a retry does not invent a draw.
                assert not pending
                assert saved.entities["bo"] == before["bo"]

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(store.load_campaign(name), store=store, roller=Roller(seed=seed))
            pending = (engine.campaign.procedure_state or {}).get("pending") or {}
            if pending.get("kind") == "waiting_roll":
                with pytest.raises(EngineError, match="Waiting for the roll"):
                    engine.system_check("bo", "Test", dc=dc, command_id="other")
                with pytest.raises(EngineError, match="command payload conflict"):
                    engine.system_check("ada", "Test", dc=dc + 1, command_id="direct-check")
            outcome = engine.system_check("ada", "Test", dc=dc, command_id="direct-check")
            assert outcome.success is True
            rolls = len(store.load_campaign(name).roll_log)
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                again = engine.system_check("ada", "Test", dc=dc, command_id="direct-check")
            assert again.success is True
            assert len(store.load_campaign(name).roll_log) == rolls
            replay = replay_playthrough(store, name)
            assert replay["ok"], replay


def test_requirement_15_direct_ember_attack_keeps_to_hit_and_damage(tmp_path):
    source = {
        "id": "ember-direct", "title": "Hall", "ruleset": "ember-lite",
        "starting_location": "hall", "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "ac": 12, "to_hit": 2, "damage": "1d4",
             "abilities": {"STR": 4}},
            {"id": "bo", "name": "Bo", "hp": 10, "ac": 10, "to_hit": 0, "damage": "1d4",
             "abilities": {"STR": 1}},
        ],
    }
    path = tmp_path / "ember.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine = _store_campaign(store, "ember-direct", source, 5)
            engine.roller = FakeRoller([12, 3])
            store.save(engine.campaign)
            before = deepcopy(store.load_campaign("ember-direct").entities)
            with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                  pytest.raises(InterruptedError)):
                engine.attack("ada", "bo", command_id="direct-attack")
            saved = store.load_campaign("ember-direct")
            assert saved.entities == before
            assert saved.procedure_state["pending"]["kind"] == "waiting_roll"
            assert saved.procedure_state["pending"]["spec"]["command_id"] == "direct-attack"

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(store.load_campaign("ember-direct"), store=store)
            engine.roller = FakeRoller([12, 3])
            draws = {"n": 0}
            original = engine.roller.roll

            def interrupt_damage(formula):
                draws["n"] += 1
                if draws["n"] > 1:
                    raise InterruptedError
                return original(formula)

            with patch.object(engine.roller, "roll", side_effect=interrupt_damage), pytest.raises(InterruptedError):
                engine.attack("ada", "bo", command_id="direct-attack")
            paused = store.load_campaign("ember-direct")
            assert paused.entities["bo"].hp == 10
            journal = ((paused.procedure_state or {}).get("pending") or {}).get("roll_journal") or {}
            assert journal.get("draws")

            engine = Engine(paused, store=store)
            engine.roller = FakeRoller([12, 3])
            outcome = engine.attack("ada", "bo", command_id="direct-attack")
            assert outcome.hit is True
            assert outcome.damage >= 1
            assert engine._resolve("bo").hp == 10 - outcome.damage
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                again = engine.attack("ada", "bo", command_id="direct-attack")
            assert again.hit is True
            assert engine._resolve("bo").hp == 10 - outcome.damage
            replay = replay_playthrough(store, "ember-direct")
            assert replay["ok"], replay


def test_requirement_15_direct_d20_attack_parks_before_the_to_hit(tmp_path):
    source = {
        "id": "d20-direct", "title": "Hall", "ruleset": "d20",
        "starting_location": "hall", "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "ac": 12, "to_hit": 2, "damage": "1d4",
             "abilities": {"STR": 2, "DEX": 3}},
            {"id": "bo", "name": "Bo", "hp": 10, "ac": 10, "to_hit": 0, "damage": "1d4",
             "abilities": {"STR": 1, "DEX": 1}},
        ],
    }
    path = tmp_path / "d20.sqlite"
    with StateStore(str(path), enable_mirror=False) as store:
        engine = _store_campaign(store, "d20-direct", source, 4)
        store.save(engine.campaign)
        before = deepcopy(store.load_campaign("d20-direct").entities)
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.attack("ada", "bo", command_id="d20-attack")
        saved = store.load_campaign("d20-direct")
        assert saved.entities == before
        assert saved.procedure_state["pending"]["route"] == "attack"

    with StateStore(str(path), enable_mirror=False) as store:
        engine = Engine(store.load_campaign("d20-direct"), store=store, roller=Roller(seed=4))
        outcome = engine.attack("ada", "bo", command_id="d20-attack")
        assert outcome.natural >= 1
        replay = replay_playthrough(store, "d20-direct")
        assert replay["ok"], replay


def test_requirement_15_direct_damage_refuses_an_open_roll(tmp_path):
    source = scene("d20")
    path = tmp_path / "damage.sqlite"
    with StateStore(str(path), enable_mirror=False) as store:
        engine = _store_campaign(store, "d20", source, 6)
        engine.stop_at_roll_pause = True
        paused = execute_action(
            {"type": "check", "actor": "ada", "ability": "Test", "dc": 10, "command_id": "hold"},
            engine,
        )
        assert paused["status"] == "waiting_roll"
        before = engine._resolve("bo").hp
        signature = engine.campaign.state_signature()
        with pytest.raises(EngineError, match="Resolve the open choice"):
            engine.apply_damage("bo", 3, command_id="hurt")
        assert engine._resolve("bo").hp == before
        assert engine.campaign.state_signature() == signature
        engine.stop_at_roll_pause = False
        execute_action(
            {"type": "check", "actor": "ada", "ability": "Test", "dc": 10, "command_id": "hold"},
            engine,
        )
        hp = engine.apply_damage("bo", 3, command_id="hurt")
        assert hp == before - 3
        assert engine.apply_damage("bo", 3, command_id="hurt") == hp


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_requirement_15_direct_quorum_retrieve_parks_the_same_command(name, tmp_path):
    source = scene(name)
    source["party"][0].update(role="composer", attention=5, refresh_attention=5)
    source["quorum"] = {"opacity": 4, "cache": [{"id": "note", "text": "Read this"}]}
    path = tmp_path / f"{name}.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine = _store_campaign(store, name, source, 5)
            store.save(engine.campaign)
            before = deepcopy(store.load_campaign(name).entities)
            with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                  pytest.raises(InterruptedError)):
                engine.quorum_move("ada", "retrieve", command_id="direct-retrieve")
            saved = store.load_campaign(name)
            assert saved.entities == before
            assert saved.procedure_state["pending"]["route"] == "quorum_retrieve"
            assert saved.procedure_state["pending"]["spec"]["command_id"] == "direct-retrieve"

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(store.load_campaign(name), store=store, roller=Roller(seed=5))
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.quorum_move("bo", "pass", command_id="other")
            result = engine.quorum_move("ada", "retrieve", command_id="direct-retrieve")
            assert result["check"]["success"] is True
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                again = engine.quorum_move("ada", "retrieve", command_id="direct-retrieve")
            assert again["check"]["success"] is True
            replay = replay_playthrough(store, name)
            assert replay["ok"], replay


def test_requirement_15_direct_react_parks_before_the_cost_and_the_die(tmp_path):
    _, engine, store = dock()
    loc = engine.campaign.entities.get(engine.campaign.current_location)
    if loc is not None:
        loc.data["environment"] = "lit"
    townsman_here(engine)
    engine._ensure_fight(engine._resolve("pc"))
    engine._resolve("pc").data["pool"] = {"Brawn": 1}
    engine.roller = FakeRoller([10, 20])
    engine.begin_pending_attack(engine._resolve("pc"), "red townsman")
    before_pool = dict(engine._resolve("pc").data["pool"])
    before_pending = deepcopy(engine._resolve("pc").data["pending_attack"])
    with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
          pytest.raises(InterruptedError)):
        engine.react("pc", "block", command_id="direct-react")
    saved = store.load_campaign(engine.campaign.id)
    assert saved.entities["pc"].data["pool"] == before_pool
    assert saved.entities["pc"].data["pending_attack"]["d20"] == before_pending["d20"]
    assert saved.procedure_state["pending"]["route"] == "react"
    restored = Engine(saved, store=store)
    restored.roller = FakeRoller([10, 20])
    held = restored.react("pc", "block", command_id="direct-react")
    assert held["d20"] == 10
    assert restored._resolve("pc").data["pool"] == {}
    with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
        again = restored.react("pc", "block", command_id="direct-react")
    assert again["d20"] == 10


def test_requirement_15_simultaneous_python_runner_keeps_the_first_answer():
    document = {
        "revision": "together",
        "resources": [],
        "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0}],
        "procedures": [{
            "id": "vote", "label": "Vote", "player_action": True,
            "steps": [
                {"op": "choice", "participants": ["ada", "bo"],
                 "options": [{"id": "yes", "label": "Yes"}, {"id": "no", "label": "No"}],
                 "as": "votes"},
                {"op": "advance", "track": "tide", "amount": 1},
            ],
        }],
    }
    started = procedures.Runner(document).start("vote", {}, actor="ada")
    assert started["status"] == "waiting_choice"
    first = procedures.resume(started["session"], {"option": "yes", "actor": "bo"})
    assert first["status"] == "waiting_choice"
    assert first["session"]["pause"]["answers"]["bo"] == "yes"
    with pytest.raises(procedures.ProcedureError, match="already answered"):
        procedures.resume(first["session"], {"option": "no", "actor": "bo"})
    finished = procedures.resume(first["session"], {"option": "no", "actor": "ada"})
    assert finished["status"] == "completed"
    assert finished["values"]['["track", "tide"]'] == 1


def test_requirement_15_historical_check_pin_still_draws_immediately():
    source = scene("d20")
    campaign = Scenario.from_dict(source).build_campaign(
        "old-d20", pinned_runtime={"kind": "legacy"},
    )
    engine = Engine(campaign)
    engine.roller = FakeRoller([12])
    outcome = engine.system_check("ada", "Test", dc=10)
    assert outcome.natural == 12
    pending = (engine.campaign.procedure_state or {}).get("pending")
    assert not pending
