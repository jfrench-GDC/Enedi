"""Requirement 15 on the Dicebound pin: a held table waits before the first die."""
from copy import deepcopy
from unittest.mock import patch

import pytest

from dmcore import core_bridge, dicebound_play
from dmcore.dice import roller_from_campaign
from dmcore.engine import Engine, EngineError
from dmcore.session import execute_action
from tests._util import FakeRoller
from tests.test_dicebound import dock, townsman_here


def _held():
    _, engine, store = dock()
    engine.stop_at_roll_pause = True
    assert dicebound_play.pinned(engine) is not None
    return engine, store


def _pending(engine):
    return (engine.campaign.procedure_state or {}).get("pending") or {}


def _continue(engine, spec):
    engine.stop_at_roll_pause = False
    try:
        return execute_action(spec, engine)
    finally:
        engine.stop_at_roll_pause = True


def test_requirement_15_the_pin_decides_and_still_waits_for_the_pool():
    engine, store = _held()
    spec = {"type": "roll_round", "actor": "pc", "command_id": "pool"}
    before = deepcopy(engine._resolve("pc").data)
    with core_bridge.python_gameplay_disabled():
        with patch.object(engine.roller, "roll", side_effect=AssertionError("drew early")):
            waiting = execute_action(spec, engine)
        assert waiting["status"] == "waiting_roll"
        assert engine._resolve("pc").data == before
        saved = store.load_campaign(engine.campaign.id)
        assert saved.procedure_state["pending"]["route"] == "roll_round"
        restored = Engine(saved, store=store, roller=roller_from_campaign(saved))
        restored.stop_at_roll_pause = True
        rolled = _continue(restored, spec)
        assert rolled["shown"]
        assert restored.campaign.procedure_state["done_procs"][0] == "open_pool"
        assert not _pending(restored)
        with patch.object(restored.roller, "roll", side_effect=AssertionError("redrew")):
            again = _continue(restored, spec)
        assert again["pool"] == rolled["pool"]


def test_requirement_15_a_refused_strike_never_waits():
    engine, _ = _held()
    townsman_here(engine)
    engine._resolve("pc").data["pool"] = {}
    before = engine.campaign.state_signature()
    with pytest.raises(EngineError):
        execute_action({"type": "strike", "actor": "pc", "target": "red townsman",
                        "attribute": "Brawn", "command_id": "fist"}, engine)
    assert not _pending(engine)
    assert engine.campaign.state_signature() == before


def test_requirement_15_a_reaction_waits_before_its_cost_and_spends_once():
    engine, store = _held()
    townsman_here(engine)
    pc = engine._resolve("pc")
    engine._scene(pc, create=True)["threat"] = True
    engine.roller = FakeRoller([18])
    assert engine.begin_pending_attack(pc, "enemy-Red Townsman")
    pc.data["pool"] = {"Finesse": 3, "Vision": 3, "Insight": 3, "Brawn": 3}
    store.save(engine.campaign)
    reaction = "dodge"
    spec = {"type": "react", "actor": "pc", "reaction": reaction, "command_id": "dodge"}
    blow = deepcopy(pc.data["pending_attack"])
    with core_bridge.python_gameplay_disabled():
        waiting = execute_action(spec, engine)
        assert waiting["status"] == "waiting_roll"
        assert pc.data["pool"] == {"Finesse": 3, "Vision": 3, "Insight": 3, "Brawn": 3}
        assert pc.data["pending_attack"] == blow
        with pytest.raises(EngineError, match="Waiting for the roll"):
            execute_action({"type": "resolve", "actor": "pc", "command_id": "skip"}, engine)
        engine.roller = FakeRoller([19, 1, 1, 1])
        done = _continue(engine, spec)
    assert done["counter"]["d20"] == 19
    spent = 12 - sum(engine._resolve("pc").data["pool"].values())
    assert spent == sum(done["counter"]["cost"].values())
    assert _continue(engine, spec)["duplicate"] is True
    assert 12 - sum(engine._resolve("pc").data["pool"].values()) == spent
