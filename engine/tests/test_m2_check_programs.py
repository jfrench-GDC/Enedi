"""Differential checks on real profiles. Old saves are the compatibility oracle."""
from copy import deepcopy
import json
from unittest.mock import patch

import pytest

from dmcore import core_bridge, systems
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore, pin_declarative_runtime
from tests._util import FakeRoller


MODES = {
    "coc7": "regular hard extreme",
    "brp": "regular hard extreme",
    "dicebound": "easy medium hard",
    "ember-lite": "easy medium hard",
    "quorum": "retrieve",
    "relay-compact": "retrieve",
    "ore": "test",
    "fitd": "action resist fortune",
    "year-zero": "test",
    "storyteller": "test",
    "vampire-masquerade": "test",
    "world-of-darkness": "test",
    "tiny": "test focus evade",
    "d20": "check save attack take10 take20 initiative",
    "fourth": "skill attack degrees power",
    "fifth": "easy hard death save attack concentration",
    "fate": "",
    "contextbound": "",
    "icrpg": "attempt hard easy effort ultimate",
    "osr": "chance thief reaction morale attack wandering save",
    "gumshoe": "clue damage contest test",
    "gurps": "success defense dodge contest",
    "amber": "compare footing endurance stuff",
}


def scene(name):
    return {"id": "room", "title": "Hall", "ruleset": name, "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": who, "name": who.title(), "hp": 10, "skills": {"Test": 3}}
                      for who in ("ada", "bo")]}


@pytest.mark.parametrize("name", MODES)
def test_real_program_matches_historical_check_and_history(name):
    scenario = Scenario.from_dict(scene(name))
    runtime = systems.resolve_runtime(name)
    legacy = (pin_declarative_runtime(runtime["spec"], runtime["revision"])
              if runtime["kind"] == "declarative" else None)
    old = scenario.build_campaign("old", pinned_runtime=legacy or {"kind": "legacy"})
    new = scenario.build_campaign("new")
    assert old.runtime == legacy
    pin = new.runtime.get("check", new.runtime)
    assert pin["kind"] == "checks" and pin["executor"] == "rust"
    assert old.entities == new.entities
    historical, installed = Engine(old), Engine(new)
    modes = [{"difficulty": m} for m in MODES[name].split()] or [
        {"purpose": p} for p in ("test", "reroll", "invoke", "plus2")]
    if name == "ore":
        modes = [{}, {"purpose": "attack"}]
    for options in modes:
        for index, (faces, bonus, penalty) in enumerate([
            ([1] * 8, 0, 0), ([20] * 8, 2, 0), ([4, 2, 6, 1, 5, 3, 2, 1], 0, 1),
            ([3, 5, 2, 1, 2, 1, 4, 5], 1, 1),
        ]):
            params = dict(options, bonus=bonus, penalty=penalty, spend=index, dc=(None, 4, 5, 10)[index],
                          focus=index == 2, invokes=index // 2)
            if name in {"dicebound", "ember-lite"}:
                params["dc"] = 12
            historical.roller = FakeRoller(faces)
            installed.roller = FakeRoller(faces)
            expected = historical.system_check("ada", "Test", **params)
            with core_bridge.python_gameplay_disabled(), patch("dmcore.engine._rating", side_effect=AssertionError):
                actual = installed.system_check("ada", "Test", **params)
            assert json.dumps(expected.to_dict(), sort_keys=True) == json.dumps(actual.to_dict(), sort_keys=True), (options, index, expected, actual)
            assert historical.roller.queue == installed.roller.queue
            for key in ("actor", "formula", "total", "dice", "modifier", "purpose", "outcome"):
                assert getattr(old.roll_log[-1], key) == getattr(new.roll_log[-1], key)
            assert json.dumps(historical._results[-1], sort_keys=True) == json.dumps(installed._results[-1], sort_keys=True)


# Each pair fixes the hit then the miss as (seed, difficulty). Rank comparisons
# have no random draws, so the opposing rank alone changes the outcome.
CASES = {
    name: pair
    for names, pair in [
        ("brp coc7", ((6, 4), (1, 4))),
        ("dicebound ember-lite d20 fourth fifth icrpg", ((1, 4), (1, 12))),
        ("quorum relay-compact fate contextbound gumshoe", ((5, 4), (1, 4))),
        ("ore", ((11, 4), (1, 4))),
        ("fitd storyteller vampire-masquerade world-of-darkness tiny osr", ((1, 4), (2, 4))),
        ("year-zero", ((5, 1), (1, 4))),
        ("gurps", ((2, 4), (1, 4))),
        ("amber", ((1, 4), (1, 1))),
    ] for name in names.split()
}


@pytest.mark.parametrize("name", MODES)
@pytest.mark.parametrize("success", [True, False])
def test_check_retry_refusal_reload_and_replay(name, success):
    seed, dc = CASES[name][0 if success else 1]
    source = scene(name)
    with StateStore(enable_mirror=False) as store, core_bridge.python_gameplay_disabled():
        c = Scenario.from_dict(source).build_campaign(name, seed=seed)
        c.seed = seed
        c.deterministic = True
        c.play_source = "human"
        c.scenario_revision = store.upsert_scenario_version(name, source, source="play")
        store.create_campaign(c)
        engine = Engine(c, store=store, roller=Roller(seed=seed))
        request = dict(type="check", actor="ada", ability="Test", dc=dc, command_id="attempt")
        with pytest.raises(EngineError):
            execute_action(dict(request, actor="absent", command_id="refusal"), engine)
        assert not engine.campaign.roll_log
        before = deepcopy(engine.campaign.entities["bo"])
        original = core_bridge._call
        pauses = []

        def reopen(function, *args, **kwargs):
            report = original(function, *args, **kwargs)
            if report.get("status") == "waiting_roll":
                pauses.append(json.loads(json.dumps(report)))
                return pauses[-1]
            return report

        persisted_before = store.load_campaign(name)

        def interrupt(function, *args, **kwargs):
            report = original(function, *args, **kwargs)
            if report.get("status") == "waiting_roll":
                raise InterruptedError("transport closed before dice")
            return report

        with patch.object(core_bridge, "_call", side_effect=interrupt), pytest.raises(InterruptedError):
            execute_action(request, engine)
        interrupted = store.load_campaign(name)
        assert not interrupted.roll_log and interrupted.entities == persisted_before.entities
        engine = Engine(interrupted, store=store, roller=Roller(seed=seed))
        with (patch.object(core_bridge, "_call", side_effect=reopen),
              patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as submit):
            result = execute_action(request, engine)
        assert submit.call_count == 1
        executor, snapshot, command = submit.call_args.args
        assert executor == "rust" and command["id"] == request["command_id"]
        assert snapshot["action_binding"]["actor"] == "ada"
        replayed = core_bridge.apply_command(executor, snapshot, command, roller=Roller(seed=seed))
        assert replayed["receipt"]["result"]["success"] is success
        assert core_bridge.replay_logged(snapshot, replayed["command_log"])["ok"]
        bad_actor = dict(command, actor="bo")
        with pytest.raises(ValueError, match="Actor is not available"):
            core_bridge.apply_command(executor, snapshot, bad_actor, roller=Roller(seed=seed))
        assert result["result"]["success"] is success
        assert len(pauses) == 1
        with patch.object(systems, "check_snapshot", side_effect=AssertionError):
            restored = Engine(store.load_campaign(name), store=store)
            assert restored.campaign.runtime == c.runtime
            assert restored.campaign.entities["bo"] == before
            assert execute_action(request, restored) == dict(result, duplicate=True)
            assert len(restored.campaign.roll_log) == 1
            replay = replay_playthrough(store, name)
            assert replay["ok"], replay
        with patch.object(core_bridge, "rust_available", return_value=False):
            with pytest.raises(EngineError, match="EXECUTOR_UNAVAILABLE"):
                execute_action(dict(request, command_id="missing"), restored)
        assert len(store.load_campaign(name).roll_log) == 1
        bad = store.load_campaign(name)
        bad.runtime.get("check", bad.runtime)["spec"]["program"]["draws"] = []
        with pytest.raises(ValueError, match="pinned check"):
            Engine(bad)


@pytest.mark.parametrize("action,face,target", [
    ("interpret", 1, "bo"), ("unravel", 1, "bo"), ("strike", 1, "bo"),
    ("strike", 20, "bo"), ("survey", 1, None), ("survey", 5, None),
    ("survey", 6, None), ("refresh", 1, None),
])
def test_installed_card_actions_match_old_pins(action, face, target):
    name = "lantern-struggle"
    scenario = Scenario.from_dict(scene(name))
    runtime = systems.resolve_runtime(name)
    legacy = pin_declarative_runtime(runtime["spec"], runtime["revision"])
    old = Engine(scenario.build_campaign("old", pinned_runtime=legacy), roller=FakeRoller([face]))
    request = dict(type="kernel_action", actor="ada", action=action, target=target, command_id="first")
    expected = execute_action(request, old)
    with (StateStore(enable_mirror=False) as store, core_bridge.python_gameplay_disabled(),
          patch("dmcore.kernels.resolve", side_effect=AssertionError)):
        campaign = scenario.build_campaign(name)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller([face]))
        before = deepcopy(campaign.entities)
        with pytest.raises(EngineError):
            execute_action(dict(request, target="absent", command_id="invalid"), engine)
        assert campaign.entities == before
        with patch.object(core_bridge, "apply_command", wraps=core_bridge.apply_command) as submit:
            result = execute_action(request, engine)
        assert submit.call_count == 1
        executor, snapshot, command = submit.call_args.args
        assert executor == "rust" and command["id"] == "first"
        applied = core_bridge.apply_command(executor, snapshot, command, roller=FakeRoller([face]))
        assert core_bridge.replay_logged(snapshot, applied["command_log"])["ok"]
        assert result == expected and "hands" not in result
        restored = Engine(store.load_campaign(name), store=store)
        assert execute_action(request, restored) == dict(result, duplicate=True)
        assert restored.campaign.entities == old.campaign.entities
        assert len(restored.campaign.event_log) == len(old.campaign.event_log)
        if action in ("interpret", "unravel"):
            with pytest.raises(EngineError):
                execute_action(dict(request, command_id="spent"), restored)
            assert store.load_campaign(name).entities == old.campaign.entities


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
@pytest.mark.parametrize("face,role,success", [(1, "composer", False), (2, "scout", True)])
def test_protocol_move_uses_the_pinned_roll(name, face, role, success):
    source = scene(name)
    source["party"][0].update(role=role, attention=5, refresh_attention=5)
    engine = Engine(Scenario.from_dict(source).build_campaign(name), roller=FakeRoller([face]))
    state = engine._quorum_state()
    state.update(opacity=4, cache=[{"id": "note", "text": "Read this"}], ledger=[])
    with (core_bridge.python_gameplay_disabled(),
          patch("dmcore.engines.quorum.retrieve", side_effect=AssertionError),
          patch("dmcore.engines.quorum.retrieve_bonus", side_effect=AssertionError)):
        result = engine.quorum_move("ada", "retrieve")
    assert result["check"]["success"] is success
    assert bool(state["cache"]) is not success
    assert bool(state["ledger"]) is success


@pytest.mark.parametrize("seed,hit", [(1, False), (5, True)])
def test_pool_interrupt_retry_and_replay(seed, hit):
    name = "lantern-struggle"
    source = scene(name)
    with (StateStore(enable_mirror=False) as store, core_bridge.python_gameplay_disabled(),
          patch("dmcore.kernels.resolve", side_effect=AssertionError)):
        campaign = Scenario.from_dict(source).build_campaign(name, seed=seed)
        campaign.seed = seed
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version(name, source, source="play")
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=seed))
        request = dict(type="kernel_action", actor="ada", action="strike", target="bo", command_id="attempt")
        original = deepcopy(store.load_campaign(name).entities)
        with patch.object(engine.roller, "roll", side_effect=InterruptedError), pytest.raises(InterruptedError):
            execute_action(request, engine)
        assert store.load_campaign(name).entities == original
        recovered = Engine(store.load_campaign(name), store=store, roller=Roller(seed=seed))
        result = execute_action(request, recovered)
        assert result["hit"] is hit
        assert result["balances"]["ada"]["effort"] == 1
        assert result["balances"]["bo"]["guard"] == (3 if hit else 5)
        restored = Engine(store.load_campaign(name), store=store)
        assert execute_action(request, restored) == dict(result, duplicate=True)
        assert len(restored.campaign.roll_log) == 1
        replay = replay_playthrough(store, name)
        assert replay["ok"], replay
        with patch.object(core_bridge, "rust_available", return_value=False):
            with pytest.raises(EngineError, match="EXECUTOR_UNAVAILABLE"):
                execute_action(dict(request, command_id="missing"), restored)
        assert store.load_campaign(name).entities == restored.campaign.entities
        assert len(store.load_campaign(name).roll_log) == 1


def test_paid_check_uses_pinned_alternatives_and_refuses_before_drawing():
    spec = systems.check_snapshot("dicebound")["spec"]["strike"]
    spec["rules"].update(fist_attributes=["Sounding", "Wind"], fist_cost=2,
                         fist_damage=3, fist_crit=True, crit_multiplier=3)
    pool = {"Sounding": 1, "Wind": 3, "Brawn": 9}
    context = dict(defence=22, penalty=0, aimed=False, shift=0, keep_low=False)
    session = {"action_binding": dict(kind="check", actor="ada", target="buoy",
                                      spec=spec, state=deepcopy(pool), context=context)}
    command = dict(type="play", actor="ada", target="buoy", id="request",
                   inputs={"preference": "Sounding"})
    roller = FakeRoller(faces=[20, 1])
    with core_bridge.python_gameplay_disabled():
        for invalid in (dict(command, target="other"), dict(command, actor="bo"),
                        dict(command, inputs={"preference": "", "defence": 1})):
            with pytest.raises(ValueError):
                core_bridge.apply_command("rust", session, invalid, roller=roller)
        refused = core_bridge.apply_command("rust", session, command, roller=roller)
        assert refused["status"] == "refused"
        assert not refused["ok"]
        assert refused["session"]["action_binding"]["state"] == pool
        retry = core_bridge.apply_command("rust", dict(session, command_log=refused["command_log"]),
                                          command, roller=roller)
        assert retry["duplicate"] and retry["receipt"] == refused["receipt"]
        assert not retry["ok"]
        assert roller.queue == [20, 1]
        command.update(id="other", inputs={"preference": ""})
        result = core_bridge.apply_command("rust", session, command, roller=roller)
        paid = result["receipt"]["result"]
        assert paid["detail"] == {"critical": True, "damage": 9}
        assert paid["payment"] == {"resource": "Wind", "amount": 2,
                                   "pool": dict(pool, Wind=1)}
        assert core_bridge.replay_logged(session, result["command_log"])["ok"]
        assert roller.queue == [1]
        assert session["action_binding"]["state"] == pool
        spec["rules"]["fist_cost"] = 4
        assert core_bridge.apply_command("rust", session, command, roller=roller)["status"] == "refused"
        assert roller.queue == [1]
