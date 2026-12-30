"""Requirement 15 gaps: simultaneous seats, family timing, and direct calls.

A parked face stays parked. The original command identity finishes the draw.
A refused action leaves the campaign unchanged. Historical pins stay on their
saved runtime.
"""
from copy import deepcopy
from unittest.mock import patch

import pytest

from dmcore import core_bridge, procedures
from dmcore.dice import Roller, roller_from_campaign
from dmcore.engine import Engine, EngineError, UnaffordableError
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
        assert saved.procedure_state["pending"]["route"] == "procedure"

    with StateStore(str(path), enable_mirror=False) as store:
        engine = Engine(store.load_campaign("d20-direct"), store=store, roller=Roller(seed=4))
        outcome = engine.attack("ada", "bo", command_id="d20-attack")
        assert outcome.natural >= 1
        replay = replay_playthrough(store, "d20-direct")
        assert replay["ok"], replay


def test_requirement_15_historical_d20_attack_still_parks_the_catalog_blow(tmp_path):
    source = {
        "id": "d20-old-attack", "title": "Hall", "ruleset": "d20",
        "starting_location": "hall", "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "ac": 12, "to_hit": 2, "damage": "1d4",
             "abilities": {"STR": 2, "DEX": 3}},
            {"id": "bo", "name": "Bo", "hp": 10, "ac": 10, "to_hit": 0, "damage": "1d4",
             "abilities": {"STR": 1, "DEX": 1}},
        ],
    }
    path = tmp_path / "d20-old.sqlite"
    with StateStore(str(path), enable_mirror=False) as store:
        campaign = Scenario.from_dict(source).build_campaign(
            "d20-old-attack", seed=4, pinned_runtime={"kind": "legacy"},
        )
        campaign.seed = 4
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version(
            "d20-old-attack", source, source="play",
        )
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=4))
        store.save(engine.campaign)
        before = deepcopy(store.load_campaign("d20-old-attack").entities)
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.attack("ada", "bo", command_id="d20-old-attack")
        saved = store.load_campaign("d20-old-attack")
        assert saved.entities == before
        assert saved.procedure_state["pending"]["route"] == "attack"

    with StateStore(str(path), enable_mirror=False) as store:
        engine = Engine(store.load_campaign("d20-old-attack"), store=store, roller=Roller(seed=4))
        outcome = engine.attack("ada", "bo", command_id="d20-old-attack")
        assert outcome.natural >= 1
        replay = replay_playthrough(store, "d20-old-attack")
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


def _procedure_campaign(store, name, doc, party, seed=7):
    from pathlib import Path
    import tempfile

    from dmcore import systems

    folder = tempfile.TemporaryDirectory()
    overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
    overlay.start()
    systems.save_profile({
        "id": name, "name": name, "family": "blank",
        "procedures": doc, "procedures_intent": "replace",
    })
    scene = {
        "id": name, "title": "Hall", "ruleset": name,
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party,
    }
    engine = _store_campaign(store, name, scene, seed)
    return engine, overlay, folder


def _pin_dock_replay(scenario, engine, store):
    engine.campaign.deterministic = True
    if engine.campaign.seed is None:
        engine.campaign.seed = 1
    source = dict(getattr(scenario, "raw", None) or {})
    if not source:
        source = {
            "id": scenario.id, "title": scenario.title, "ruleset": scenario.ruleset,
            "starting_location": scenario.starting_location,
        }
    engine.campaign.scenario_revision = store.upsert_scenario_version(
        engine.campaign.id, source, source="play",
    )
    store.save(engine.campaign)


def _seat_dock(seed):
    # A replay rebuilds the table from its seed, and the seed also places clues.
    scenario, _, store = dock()
    campaign = scenario.build_campaign("seated-dock", seed=seed)
    campaign.seed = seed
    store.create_campaign(campaign)
    engine = Engine(campaign, store=store, roller=Roller(seed=seed))
    _pin_dock_replay(scenario, engine, store)
    return scenario, engine, store


def _act(engine, spec):
    return execute_action(spec, engine)


def _ready_knife_and_townsman(engine):
    """Seat the knife, the townsman, and a ready hand through logged commands."""
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool"})
    _act(engine, {"type": "talk", "actor": "pc", "topic": "ask", "command_id": "ask"})
    granted = _act(engine, {
        "type": "talk", "actor": "pc", "topic": "knife",
        "ability": "Insight", "command_id": "knife",
    })
    assert granted.get("granted") == "knife"
    _act(engine, {"type": "equip", "actor": "pc", "item": "knife", "command_id": "equip-knife"})
    _act(engine, {"type": "remain", "actor": "pc", "command_id": "stay"})
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool-2"})
    _act(engine, {"type": "resolve", "actor": "pc", "command_id": "resolve-blow"})


def test_requirement_15_dicebound_pool_parks_before_the_faces():
    scenario, engine, store = _seat_dock(1)
    before_pool = deepcopy(engine._resolve("pc").data.get("pool"))
    before_dice = deepcopy(engine._resolve("pc").data.get("dice"))
    with core_bridge.python_gameplay_disabled():
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.roll_round("pc", command_id="pool-round")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data.get("pool") == before_pool
        assert saved.entities["pc"].data.get("dice") == before_dice
        assert saved.procedure_state["pending"]["route"] == "roll_round"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        with pytest.raises(EngineError, match="Waiting for the roll"):
            restored.spend_face_point("pc", "ash", 2, "Insight", command_id="face-while-pool")
        pool = restored.roll_round("pc", command_id="pool-round")
        assert isinstance(pool, dict)
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.roll_round("pc", command_id="pool-round")
        assert again == pool
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay


def test_requirement_15_dicebound_strike_parks_before_the_cost_and_the_die(tmp_path):
    scenario, engine, store = _seat_dock(1)
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool"})
    _act(engine, {"type": "remain", "actor": "pc", "command_id": "stay"})
    before_pool = dict(engine._resolve("pc").data["pool"])
    before_hp = engine._resolve("enemy-Red Townsman").hp
    with core_bridge.python_gameplay_disabled():
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.strike("pc", "red townsman", attribute="Brawn", command_id="fist")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == before_pool
        assert saved.entities["enemy-Red Townsman"].hp == before_hp
        assert saved.procedure_state["pending"]["route"] == "strike"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        struck = restored.strike("pc", "red townsman", attribute="Brawn", command_id="fist")
        assert struck["d20"] >= 1
        assert restored._resolve("pc").data["pool"].get("Brawn", 0) == before_pool.get("Brawn", 0) - 1
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.strike("pc", "red townsman", attribute="Brawn", command_id="fist")
        assert again["d20"] == struck["d20"]
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay


def test_requirement_15_dicebound_strike_hits_and_spends_one_of_a_set_pool():
    scenario, engine, store = dock()
    _pin_dock_replay(scenario, engine, store)
    loc = engine.campaign.entities.get(engine.campaign.current_location)
    if loc is not None:
        loc.data["environment"] = "lit"
    engine._scene(engine._resolve("pc"), create=True)["threat"] = True
    townsman_here(engine)
    engine._resolve("pc").data["pool"] = {"Brawn": 2}
    before_pool = dict(engine._resolve("pc").data["pool"])
    before_hp = engine._resolve("enemy-Red Townsman").hp
    with core_bridge.python_gameplay_disabled():
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.strike("pc", "red townsman", attribute="Brawn", command_id="fist")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == before_pool
        assert saved.entities["enemy-Red Townsman"].hp == before_hp
        assert saved.procedure_state["pending"]["route"] == "strike"
        restored = Engine(saved, store=store)
        restored.roller = FakeRoller([15])
        struck = restored.strike("pc", "red townsman", attribute="Brawn", command_id="fist")
        assert struck["hit"] is True
        assert restored._resolve("pc").data["pool"] == {"Brawn": 1}
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.strike("pc", "red townsman", attribute="Brawn", command_id="fist")
        assert again["d20"] == struck["d20"]


def test_requirement_15_dicebound_face_refuses_an_open_pool_and_keeps_the_point():
    from dmcore.dice import normalise_face

    scenario, engine, store = _seat_dock(3)
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool"})
    looked = _act(engine, {"type": "look", "actor": "pc", "command_id": "earn-face"})
    assert looked["result"] in ("success", "crit")
    assert engine._resolve("pc").data["face_points"] == 1
    with core_bridge.python_gameplay_disabled():
        engine.stop_at_roll_pause = True
        paused = execute_action(
            {"type": "roll_round", "actor": "pc", "command_id": "hold-pool"},
            engine,
        )
        assert paused["status"] == "waiting_roll"
        pc = engine._resolve("pc")
        ash = next(i for i, die in enumerate(pc.data["dice"]) if die.get("id") == "ash")
        blank = next(
            i for i, face in enumerate(pc.data["dice"][ash]["faces"])
            if not normalise_face(face)
        )
        before = engine.campaign.state_signature()
        with pytest.raises(EngineError, match="Waiting for the roll"):
            engine.spend_face_point("pc", ash, blank, "Insight", command_id="face-held")
        assert engine.campaign.state_signature() == before
        assert engine._resolve("pc").data["face_points"] == 1
        pending = (engine.campaign.procedure_state or {}).get("pending") or {}
        assert pending.get("route") == "roll_round"
        engine.stop_at_roll_pause = False
        execute_action({"type": "roll_round", "actor": "pc", "command_id": "hold-pool"}, engine)
        spent = engine.spend_face_point("pc", ash, blank, "Insight", command_id="face-after")
        assert spent["face_points"] == 0
        pending = (engine.campaign.procedure_state or {}).get("pending") or {}
        assert pending.get("kind") != "waiting_roll"
        again = engine.spend_face_point("pc", ash, blank, "Insight", command_id="face-after")
        assert again["face_points"] == 0
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay


def test_requirement_15_procedure_pool_face_and_strike_park_the_direct_command(tmp_path):
    from dmcore.blank_play import change_face_document, open_pool_document, strike_document

    party = [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
    path = tmp_path / "procedure-dice.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine, overlay, folder = _procedure_campaign(
                store, "pool-direct", open_pool_document(), party,
            )
            try:
                before = deepcopy(store.load_campaign("pool-direct").entities)
                with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                      pytest.raises(InterruptedError)):
                    engine.kernel_action("ada", "open_pool", command_id="pool-direct")
                saved = store.load_campaign("pool-direct")
                assert saved.entities["ada"].hp == before["ada"].hp
                assert saved.entities["bo"].hp == before["bo"].hp
                assert saved.procedure_state["pending"]["route"] == "procedure"
            finally:
                overlay.stop()
                folder.cleanup()

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(store.load_campaign("pool-direct"), store=store, roller=Roller(seed=7))
            opened = engine.kernel_action("ada", "open_pool", command_id="pool-direct")
            assert opened["outcome"]["id"] == "resolved"
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                again = engine.kernel_action("ada", "open_pool", command_id="pool-direct")
            assert again["duplicate"] is True

    face_doc = change_face_document()
    pool_doc = open_pool_document()
    face_doc["procedures"].extend(pool_doc["procedures"])
    face_doc["dice"] = pool_doc["dice"]
    with core_bridge.python_gameplay_disabled():
        with StateStore(enable_mirror=False) as store:
            engine, overlay, folder = _procedure_campaign(
                store, "face-held", face_doc, party,
            )
            try:
                engine.stop_at_roll_pause = True
                paused = execute_action({
                    "type": "kernel_action", "actor": "ada", "action": "open_pool",
                    "command_id": "face-pool",
                }, engine)
                assert paused["outcome"]["id"] == "waiting"
                before = engine.campaign.state_signature()
                with pytest.raises(EngineError, match="Waiting for the roll"):
                    engine.kernel_action("ada", "change_face", command_id="face-during-pool")
                assert engine.campaign.state_signature() == before
            finally:
                overlay.stop()
                folder.cleanup()

    with core_bridge.python_gameplay_disabled():
        with StateStore(str(tmp_path / "strike-direct.sqlite"), enable_mirror=False) as store:
            engine, overlay, folder = _procedure_campaign(
                store, "strike-direct", strike_document(), party,
            )
            try:
                before_pool = deepcopy(store.load_campaign("strike-direct").entities)
                with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                      pytest.raises(InterruptedError)):
                    engine.kernel_action(
                        "ada", "strike", target="bo", command_id="strike-direct",
                    )
                saved = store.load_campaign("strike-direct")
                assert saved.entities["ada"].hp == before_pool["ada"].hp
                assert saved.entities["bo"].hp == before_pool["bo"].hp
                assert saved.procedure_state["pending"]["route"] == "procedure"
                engine = Engine(saved, store=store, roller=Roller(seed=7))
                struck = engine.kernel_action(
                    "ada", "strike", target="bo", command_id="strike-direct",
                )
                assert struck["outcome"]["id"] == "resolved"
            finally:
                overlay.stop()
                folder.cleanup()


@pytest.mark.parametrize("ruleset,action,needs_target", [
    ("d20", "attack", True),
    ("fifth", "attack", True),
    ("fourth", "attack", True),
    ("osr", "attack", True),
    ("tiny", "advantage", False),
    ("icrpg", "hard", False),
    ("gurps", "success", False),
    ("ore", "strike", True),
])
def test_requirement_15_wave3_procedure_combat_parks_the_direct_command(
    ruleset, action, needs_target, tmp_path,
):
    source = {
        "id": f"{ruleset}-combat", "title": "Hall", "ruleset": ruleset,
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10, "fp": 1,
             "abilities": {"STR": 4, "WIS": 4, "DEX": 2, "CON": 1},
             "skills": {"Guns": 9, "Fighting": 9}, "stats": {"DEX": 4, "Dodge": 9}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10, "fp": 1,
             "abilities": {"STR": 1, "WIS": 1, "DEX": 1, "CON": 1},
             "skills": {"Guns": 18, "Fighting": 9}, "stats": {"DEX": 1, "Dodge": 7}},
        ],
    }
    path = tmp_path / f"{ruleset}.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine = _store_campaign(store, f"{ruleset}-combat", source, 7)
            assert engine.procedure_doc is not None
            before = deepcopy(store.load_campaign(f"{ruleset}-combat").entities)
            kwargs = {"command_id": f"{ruleset}-blow"}
            if needs_target:
                kwargs["target"] = "bo"
            with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                  pytest.raises(InterruptedError)):
                if ruleset in ("d20", "fifth", "fourth", "osr") and action == "attack":
                    engine.attack("ada", "bo", command_id=f"{ruleset}-blow")
                else:
                    engine.kernel_action("ada", action, **kwargs)
            saved = store.load_campaign(f"{ruleset}-combat")
            assert saved.entities["ada"].hp == before["ada"].hp
            assert saved.entities["bo"].hp == before["bo"].hp
            assert saved.procedure_state["pending"]["route"] == "procedure"
            assert saved.procedure_state["pending"]["spec"]["command_id"] == f"{ruleset}-blow"

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(store.load_campaign(f"{ruleset}-combat"), store=store, roller=Roller(seed=7))
            kwargs = {"command_id": f"{ruleset}-blow"}
            if needs_target:
                kwargs["target"] = "bo"
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.kernel_action("bo", action, command_id="other-blow",
                                     **({"target": "ada"} if needs_target else {}))
            if ruleset in ("d20", "fifth", "fourth", "osr") and action == "attack":
                finished = engine.attack("ada", "bo", command_id=f"{ruleset}-blow")
                assert finished.natural >= 1
                with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                    again = engine.attack("ada", "bo", command_id=f"{ruleset}-blow")
                assert again.natural == finished.natural
            else:
                finished = engine.kernel_action("ada", action, **kwargs)
                assert finished["outcome"]["id"] in ("resolved", "success", "failure")
                with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                    again = engine.kernel_action("ada", action, **kwargs)
                assert again["duplicate"] is True
            replay = replay_playthrough(store, f"{ruleset}-combat")
            assert replay["ok"], replay


def _frame_retrieve_and_seal_document():
    from dmcore.blank_play import quorum_retrieve_document, quorum_seal_document

    retrieve = quorum_retrieve_document()
    seal = quorum_seal_document()
    merged = dict(retrieve)
    merged["revision"] = "m2-quorum-retrieve-seal"
    merged["procedures"] = list(retrieve["procedures"]) + list(seal["procedures"])
    resources = {row["id"]: row for row in retrieve.get("resources") or []}
    for row in seal.get("resources") or []:
        resources.setdefault(row["id"], row)
    merged["resources"] = list(resources.values())
    merged["zones"] = seal.get("zones")
    merged["cards"] = seal.get("cards")
    return merged


def test_requirement_15_frame_procedure_retrieve_and_later_seal(tmp_path):
    party = [
        {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10, "role": "composer",
         "abilities": {"STR": 1}},
        {"id": "bo", "name": "Bo", "hp": 11, "max_hp": 11, "role": "scout",
         "abilities": {"STR": 2}},
    ]
    path = tmp_path / "frame.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine, overlay, folder = _procedure_campaign(
                store, "frame-retrieve", _frame_retrieve_and_seal_document(), party,
            )
            try:
                before = deepcopy(store.load_campaign("frame-retrieve").entities)
                with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                      pytest.raises(InterruptedError)):
                    engine.kernel_action("ada", "retrieve", command_id="frame-retrieve")
                saved = store.load_campaign("frame-retrieve")
                assert saved.entities["ada"].hp == before["ada"].hp
                assert saved.entities["bo"].hp == before["bo"].hp
                assert saved.procedure_state["pending"]["route"] == "procedure"
            finally:
                overlay.stop()
                folder.cleanup()

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(
                store.load_campaign("frame-retrieve"), store=store, roller=Roller(seed=7),
            )
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.kernel_action("bo", "retrieve", command_id="other-retrieve")
            before_seal = engine.campaign.state_signature()
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.kernel_action("ada", "seal", command_id="frame-seal-held")
            assert engine.campaign.state_signature() == before_seal
            pending = (engine.campaign.procedure_state or {}).get("pending") or {}
            assert pending.get("route") == "procedure"
            finished = engine.kernel_action("ada", "retrieve", command_id="frame-retrieve")
            assert finished["outcome"]["id"] in ("resolved", "success", "failure")
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                again = engine.kernel_action("ada", "retrieve", command_id="frame-retrieve")
            assert again["duplicate"] is True
            sealed = engine.kernel_action("ada", "seal", command_id="frame-seal")
            assert sealed["outcome"]["id"] == "resolved"
            pending = (engine.campaign.procedure_state or {}).get("pending") or {}
            assert pending.get("kind") != "waiting_roll"
            again_seal = engine.kernel_action("ada", "seal", command_id="frame-seal")
            assert again_seal["duplicate"] is True
            replay = replay_playthrough(store, "frame-retrieve")
            assert replay["ok"], replay


def test_requirement_15_catalog_frame_seal_waits_for_the_retrieve_park(tmp_path):
    source = {
        "id": "quorum-frame", "title": "Hall", "ruleset": "quorum",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "role": "composer",
             "attention": 5, "refresh_attention": 5},
            {"id": "bo", "name": "Bo", "hp": 10, "role": "scout",
             "attention": 5, "refresh_attention": 5},
        ],
        "facts": [{"id": "seed-carrier", "text": "Carrier holds"}],
        "quorum": {
            "opacity": 4,
            "cache": [{"id": "note", "text": "Read this"}],
            "ledger": [{"id": "seed-carrier", "text": "Carrier holds"}],
        },
    }
    path = tmp_path / "quorum-frame.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine = _store_campaign(store, "quorum-frame", source, 5)
            engine.quorum_move(
                "ada", "propose", text="Carrier holds", cites=["seed-carrier"],
                command_id="frame-propose",
            )
            engine.quorum_move("bo", "pass", command_id="frame-pass")
            engine.stop_at_roll_pause = True
            paused = execute_action(
                {"type": "retrieve", "actor": "ada", "command_id": "frame-retrieve"},
                engine,
            )
            assert paused["status"] == "waiting_roll"
            before = engine.campaign.state_signature()
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.quorum_move("ada", "seal", command_id="frame-seal")
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.quorum_move("bo", "cite", warrant="w", cite="seed-carrier",
                                   command_id="frame-cite")
            assert engine.campaign.state_signature() == before
            engine.stop_at_roll_pause = False
            execute_action(
                {"type": "retrieve", "actor": "ada", "command_id": "frame-retrieve"},
                engine,
            )
            sealed = engine.quorum_move("bo", "seal", command_id="frame-seal-after")
            again = engine.quorum_move("bo", "seal", command_id="frame-seal-after")
            assert again.get("digest") == sealed.get("digest")
            replay = replay_playthrough(store, "quorum-frame")
            assert replay["ok"], replay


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


def test_requirement_15_dicebound_card_look_study_and_improvise_park_before_the_spend():
    scenario, engine, store = _seat_dock(19)
    _ready_knife_and_townsman(engine)
    _act(engine, {
        "type": "strike", "actor": "pc", "target": "red townsman",
        "attribute": "Brawn", "command_id": "spend-brawn",
    })
    with core_bridge.python_gameplay_disabled():
        before = engine.campaign.state_signature()
        with pytest.raises(UnaffordableError):
            engine.use_ability("pc", "knife", "hard_stab", target="red townsman", command_id="broke")
        pending = (engine.campaign.procedure_state or {}).get("pending") or {}
        assert pending.get("kind") != "waiting_roll"
        assert engine.campaign.state_signature() == before
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay

    scenario, engine, store = _seat_dock(19)
    _ready_knife_and_townsman(engine)
    with core_bridge.python_gameplay_disabled():
        before_pool = dict(engine._resolve("pc").data["pool"])
        before_hp = engine._resolve("enemy-Red Townsman").hp
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.use_ability("pc", "knife", "hard_stab", target="red townsman", command_id="stab")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == before_pool
        assert saved.entities["enemy-Red Townsman"].hp == before_hp
        assert saved.procedure_state["pending"]["route"] == "use_ability"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        played = restored.use_ability(
            "pc", "knife", "hard_stab", target="red townsman", command_id="stab",
        )
        assert played["cost"] == {"Finesse": 1, "Brawn": 1}
        assert "Brawn" not in (restored._resolve("pc").data.get("pool") or {})
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.use_ability(
                "pc", "knife", "hard_stab", target="red townsman", command_id="stab",
            )
        assert again["result"] == played["result"]
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay

    scenario, engine, store = _seat_dock(3)
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool"})
    with core_bridge.python_gameplay_disabled():
        before_pool = dict(engine._resolve("pc").data["pool"])
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.look("pc", command_id="look")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == before_pool
        assert saved.procedure_state["pending"]["route"] == "look"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        looked = restored.look("pc", command_id="look")
        assert looked["kind"] == "look"
        assert restored._resolve("pc").data["pool"].get("Vision", 0) == before_pool.get("Vision", 0) - 1
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.look("pc", command_id="look")
        assert again["result"] == looked["result"]
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay

    scenario, engine, store = _seat_dock(4)
    _act(engine, {"type": "glance", "actor": "pc", "command_id": "glance"})
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool"})
    with core_bridge.python_gameplay_disabled():
        before_pool = dict(engine._resolve("pc").data["pool"])
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.study_mark("pc", "barrel", command_id="study")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == before_pool
        assert saved.procedure_state["pending"]["route"] == "study"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        studied = restored.study_mark("pc", "barrel", command_id="study")
        assert studied["kind"] == "study"
        assert "Vision" not in (restored._resolve("pc").data.get("pool") or {})
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.study_mark("pc", "barrel", command_id="study")
        assert again.get("already") or again["result"] == studied["result"]
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay

    scenario, engine, store = _seat_dock(1)
    _act(engine, {"type": "glance", "actor": "pc", "command_id": "glance"})
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool"})
    _act(engine, {"type": "remain", "actor": "pc", "command_id": "stay"})
    with core_bridge.python_gameplay_disabled():
        before_pool = dict(engine._resolve("pc").data["pool"])
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.improvise("pc", "nail-board", "Swing", target="red townsman", command_id="swing")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == before_pool
        assert saved.entities["nail-board"].data.get("uses") == 1
        assert saved.procedure_state["pending"]["route"] == "improvise"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        swung = restored.improvise(
            "pc", "nail-board", "Swing", target="red townsman", command_id="swing",
        )
        assert swung["improvised"] is True
        assert restored._resolve("nail-board").data.get("uses") == 0
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.improvise(
                "pc", "nail-board", "Swing", target="red townsman", command_id="swing",
            )
        assert again["result"] == swung["result"]
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay


def test_requirement_15_dicebound_card_look_study_and_improvise_spend_a_set_pool():
    scenario, engine, store = dock(armed=True)
    _pin_dock_replay(scenario, engine, store)
    townsman_here(engine)
    engine._resolve("pc").data["pool"] = {}
    store.save(engine.campaign)
    with core_bridge.python_gameplay_disabled():
        with pytest.raises(UnaffordableError):
            engine.use_ability("pc", "knife", "hard_stab", target="red townsman", command_id="broke")
        pending = (engine.campaign.procedure_state or {}).get("pending") or {}
        assert pending.get("kind") != "waiting_roll"
        engine._resolve("pc").data["pool"] = {"Brawn": 3, "Finesse": 1}
        store.save(engine.campaign)
        before_pool = dict(engine._resolve("pc").data["pool"])
        before_hp = engine._resolve("enemy-Red Townsman").hp
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.use_ability("pc", "knife", "hard_stab", target="red townsman", command_id="stab")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == before_pool
        assert saved.entities["enemy-Red Townsman"].hp == before_hp
        assert saved.procedure_state["pending"]["route"] == "use_ability"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        played = restored.use_ability(
            "pc", "knife", "hard_stab", target="red townsman", command_id="stab",
        )
        assert played["cost"] == {"Finesse": 1, "Brawn": 1}
        assert restored._resolve("pc").data["pool"] == {"Brawn": 2}
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.use_ability(
                "pc", "knife", "hard_stab", target="red townsman", command_id="stab",
            )
        assert again["result"] == played["result"]

    scenario, engine, store = dock()
    _pin_dock_replay(scenario, engine, store)
    engine._resolve("pc").data["pool"] = {"Vision": 2}
    store.save(engine.campaign)
    with core_bridge.python_gameplay_disabled():
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.look("pc", command_id="look")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == {"Vision": 2}
        assert saved.procedure_state["pending"]["route"] == "look"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        looked = restored.look("pc", command_id="look")
        assert looked["kind"] == "look"
        assert restored._resolve("pc").data["pool"] == {"Vision": 1}
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.look("pc", command_id="look")
        assert again["result"] == looked["result"]

    scenario, engine, store = dock()
    _pin_dock_replay(scenario, engine, store)
    engine.glance("pc")
    engine._resolve("pc").data["pool"] = {"Vision": 1, "Insight": 1}
    store.save(engine.campaign)
    with core_bridge.python_gameplay_disabled():
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.study_mark("pc", "barrel", command_id="study")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == {"Vision": 1, "Insight": 1}
        assert saved.procedure_state["pending"]["route"] == "study"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        studied = restored.study_mark("pc", "barrel", command_id="study")
        assert studied["kind"] == "study"
        assert "Vision" not in (restored._resolve("pc").data.get("pool") or {})
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.study_mark("pc", "barrel", command_id="study")
        assert again.get("already") or again["result"] == studied["result"]

    scenario, engine, store = dock()
    _pin_dock_replay(scenario, engine, store)
    engine.glance("pc")
    townsman_here(engine)
    engine._scene(engine._resolve("pc"), create=True)["threat"] = True
    engine._resolve("pc").data["pool"] = {"Brawn": 2}
    store.save(engine.campaign)
    with core_bridge.python_gameplay_disabled():
        with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
              pytest.raises(InterruptedError)):
            engine.improvise("pc", "nail-board", "Swing", target="red townsman", command_id="swing")
        saved = store.load_campaign(engine.campaign.id)
        assert saved.entities["pc"].data["pool"] == {"Brawn": 2}
        assert saved.entities["nail-board"].data.get("uses") == 1
        assert saved.procedure_state["pending"]["route"] == "improvise"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        swung = restored.improvise(
            "pc", "nail-board", "Swing", target="red townsman", command_id="swing",
        )
        assert swung["improvised"] is True
        assert restored._resolve("nail-board").data.get("uses") == 0
        with patch.object(restored.roller, "roll", side_effect=AssertionError("unexpected redraw")):
            again = restored.improvise(
                "pc", "nail-board", "Swing", target="red townsman", command_id="swing",
            )
        assert again["result"] == swung["result"]


def test_requirement_15_dicebound_recall_refuses_an_open_look_and_does_not_park():
    scenario, engine, store = _seat_dock(4)
    _act(engine, {"type": "glance", "actor": "pc", "command_id": "glance"})
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool"})
    studied = _act(engine, {"type": "study", "actor": "pc", "feature": "barrel", "command_id": "study"})
    assert studied["kind"] == "study"
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool-2"})
    _act(engine, {"type": "roll_round", "actor": "pc", "command_id": "pool-3"})
    with core_bridge.python_gameplay_disabled():
        engine.stop_at_roll_pause = True
        paused = execute_action(
            {"type": "look", "actor": "pc", "command_id": "hold-look"},
            engine,
        )
        assert paused["status"] == "waiting_roll"
        before = engine.campaign.state_signature()
        insight = engine._resolve("pc").data["pool"]["Insight"]
        with pytest.raises(EngineError, match="Waiting for the roll"):
            engine.recall_mark("pc", "barrel", command_id="recall-held")
        assert engine.campaign.state_signature() == before
        assert engine._resolve("pc").data["pool"]["Insight"] == insight
        pending = (engine.campaign.procedure_state or {}).get("pending") or {}
        assert pending.get("route") == "look"
        engine.stop_at_roll_pause = False
        execute_action({"type": "look", "actor": "pc", "command_id": "hold-look"}, engine)
        recalled = engine.recall_mark("pc", "barrel", command_id="recall-after")
        assert recalled["kind"] == "recall"
        pending = (engine.campaign.procedure_state or {}).get("pending") or {}
        assert pending.get("kind") != "waiting_roll"
        again = engine.recall_mark("pc", "barrel", command_id="recall-after")
        assert again["kind"] == "recall"
        replay = replay_playthrough(store, engine.campaign.id)
        assert replay["ok"], replay


def test_requirement_15_dicebound_recall_keeps_a_set_insight_while_a_look_waits():
    scenario, engine, store = dock()
    _pin_dock_replay(scenario, engine, store)
    engine.glance("pc")
    pc = engine._resolve("pc")
    hall = engine._scene(pc, create=True)
    hall["features"] = list({*(hall.get("features") or []), "barrel"})
    hall["marks_seen"] = ["barrel"]
    pc.data["pool"] = {"Insight": 1, "Vision": 1}
    store.save(engine.campaign)
    with core_bridge.python_gameplay_disabled():
        engine.stop_at_roll_pause = True
        paused = execute_action(
            {"type": "look", "actor": "pc", "command_id": "hold-look"},
            engine,
        )
        assert paused["status"] == "waiting_roll"
        before = engine.campaign.state_signature()
        with pytest.raises(EngineError, match="Waiting for the roll"):
            engine.recall_mark("pc", "barrel", command_id="recall-held")
        assert engine.campaign.state_signature() == before
        assert engine._resolve("pc").data["pool"]["Insight"] == 1
        pending = (engine.campaign.procedure_state or {}).get("pending") or {}
        assert pending.get("route") == "look"
        engine.stop_at_roll_pause = False
        execute_action({"type": "look", "actor": "pc", "command_id": "hold-look"}, engine)
        engine._resolve("pc").data.setdefault("pool", {})["Insight"] = 1
        store.save(engine.campaign)
        recalled = engine.recall_mark("pc", "barrel", command_id="recall-after")
        assert recalled["kind"] == "recall"
        pending = (engine.campaign.procedure_state or {}).get("pending") or {}
        assert pending.get("kind") != "waiting_roll"
        again = engine.recall_mark("pc", "barrel", command_id="recall-after")
        assert again["kind"] == "recall"


@pytest.mark.parametrize("name", [
    "coc7", "brp", "dicebound", "quorum", "relay-compact", "fitd", "year-zero",
    "storyteller", "vampire-masquerade", "world-of-darkness", "fate",
    "contextbound", "gumshoe", "amber",
])
def test_requirement_15_leftover_catalog_attack_parks_without_a_wave3_overlay(name, tmp_path):
    source = scene(name)
    source["party"][0].update(ac=12, to_hit=2, damage="1d4")
    source["party"][1].update(ac=10, to_hit=0, damage="1d4")
    path = tmp_path / f"{name}-attack.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine = _store_campaign(store, name, source, 5)
            assert engine.procedure_doc is None
            before = deepcopy(store.load_campaign(name).entities)
            with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                  pytest.raises(InterruptedError)):
                engine.attack("ada", "bo", command_id="leftover-blow")
            saved = store.load_campaign(name)
            assert saved.entities["ada"].hp == before["ada"].hp
            assert saved.entities["bo"].hp == before["bo"].hp
            assert saved.procedure_state["pending"]["kind"] == "waiting_roll"
            assert saved.procedure_state["pending"]["spec"]["command_id"] == "leftover-blow"

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(store.load_campaign(name), store=store, roller=Roller(seed=5))
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.attack("bo", "ada", command_id="other-blow")
            outcome = engine.attack("ada", "bo", command_id="leftover-blow")
            assert outcome.natural >= 1
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                again = engine.attack("ada", "bo", command_id="leftover-blow")
            assert again.natural == outcome.natural
            replay = replay_playthrough(store, name)
            assert replay["ok"], replay


def test_requirement_15_catalog_lantern_fixture_parks_leftover_attack(tmp_path):
    from pathlib import Path

    from dmcore.scenario import load_scenario

    fixture = Path(__file__).resolve().parent / "python_games" / "scenarios" / "fixtures" / "lantern_struggle.yaml"
    scenario = load_scenario(str(fixture))
    path = tmp_path / "lantern-fixture.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            campaign = scenario.build_campaign("lantern-struggle", seed=5)
            campaign.seed = 5
            campaign.deterministic = True
            campaign.play_source = "human"
            campaign.scenario_revision = store.upsert_scenario_version(
                "lantern-struggle", scenario.raw, source="play",
            )
            store.create_campaign(campaign)
            engine = Engine(campaign, store=store, roller=Roller(seed=5))
            assert engine.procedure_doc is not None
            assert "attack" not in engine._procedure_action_ids()
            before = deepcopy(store.load_campaign("lantern-struggle").entities)
            with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                  pytest.raises(InterruptedError)):
                engine.attack("pc", "mark", command_id="leftover-blow")
            saved = store.load_campaign("lantern-struggle")
            assert saved.entities["pc"].hp == before["pc"].hp
            assert saved.entities["mark"].hp == before["mark"].hp
            assert saved.procedure_state["pending"]["kind"] == "waiting_roll"
            assert saved.procedure_state["pending"]["route"] == "pinned"
            assert saved.procedure_state["pending"]["spec"]["command_id"] == "leftover-blow"

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(store.load_campaign("lantern-struggle"), store=store, roller=Roller(seed=5))
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.kernel_action("pc", "survey", command_id="other-survey")
            outcome = engine.attack("pc", "mark", command_id="leftover-blow")
            assert outcome.natural >= 1
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                again = engine.attack("pc", "mark", command_id="leftover-blow")
            assert again.natural == outcome.natural
            replay = replay_playthrough(store, "lantern-struggle")
            assert replay["ok"], replay


@pytest.mark.parametrize("ruleset", ["tiny", "icrpg", "gurps", "ore"])
def test_requirement_15_wave3_overlay_without_attack_still_parks_engine_attack(ruleset, tmp_path):
    source = {
        "id": f"{ruleset}-left-attack", "title": "Hall", "ruleset": ruleset,
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "max_hp": 10, "fp": 1, "ac": 12,
             "to_hit": 2, "damage": "1d4",
             "abilities": {"STR": 4, "WIS": 4, "DEX": 2, "CON": 1},
             "skills": {"Guns": 9, "Fighting": 9, "Brawling": 12},
             "stats": {"DEX": 4, "Dodge": 9}},
            {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10, "fp": 1, "ac": 10,
             "to_hit": 0, "damage": "1d4",
             "abilities": {"STR": 1, "WIS": 1, "DEX": 1, "CON": 1},
             "skills": {"Guns": 18, "Fighting": 9, "Brawling": 10},
             "stats": {"DEX": 1, "Dodge": 7}},
        ],
    }
    path = tmp_path / f"{ruleset}-left.sqlite"
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine = _store_campaign(store, f"{ruleset}-left-attack", source, 7)
            assert engine.procedure_doc is not None
            assert "attack" not in engine._procedure_action_ids()
            before = deepcopy(store.load_campaign(f"{ruleset}-left-attack").entities)
            with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                  pytest.raises(InterruptedError)):
                engine.attack("ada", "bo", command_id="left-blow")
            saved = store.load_campaign(f"{ruleset}-left-attack")
            assert saved.entities["ada"].hp == before["ada"].hp
            assert saved.entities["bo"].hp == before["bo"].hp
            assert saved.procedure_state["pending"]["route"] == "pinned"

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(
                store.load_campaign(f"{ruleset}-left-attack"), store=store, roller=Roller(seed=7),
            )
            with pytest.raises(EngineError, match="Waiting for the roll"):
                engine.attack("bo", "ada", command_id="other-blow")
            outcome = engine.attack("ada", "bo", command_id="left-blow")
            assert outcome.natural >= 1
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                again = engine.attack("ada", "bo", command_id="left-blow")
            assert again.natural == outcome.natural
            replay = replay_playthrough(store, f"{ruleset}-left-attack")
            assert replay["ok"], replay
