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
            "party": [{"id": who, "name": who.title(), "hp": 10, "skills": {"Test": 3},
                       "fate_points": 30}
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
            if name == "gumshoe":
                # Pinned catalog spends reduce the rating that paid. Restore the
                # compared sheets so the next Outcome still grades the same pool
                # as the historical check. Catalog tests lock the spend write.
                for who in ("ada", "bo"):
                    historical._resolve(who).data["skills"] = {"Test": 3}
                    installed._resolve(who).data["skills"] = {"Test": 3}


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
def test_check_retry_refusal_reload_and_replay(name, success, tmp_path):
    """M2 / 24: match the historical seated check and reopen its installed Rust replacement."""
    seed, dc = CASES[name][0 if success else 1]
    source = scene(name)
    scenario = Scenario.from_dict(source)
    runtime = systems.resolve_runtime(name)
    legacy = (pin_declarative_runtime(runtime["spec"], runtime["revision"])
              if runtime["kind"] == "declarative" else {"kind": "legacy"})
    request = dict(type="check", actor="ada", ability="Test", dc=dc, command_id="attempt")
    historical = Engine(scenario.build_campaign("old", seed=seed, pinned_runtime=legacy),
                        roller=Roller(seed=seed))
    # Compare the desk payload: the legacy ORE set pairs start as Python tuples,
    # but both transports send the same ordered JSON arrays.
    expected = json.loads(json.dumps(execute_action(request, historical)))

    def projections(engine):
        return {seat: engine.view(seat)["characters"] for seat in (None, "ada", "bo")}

    def roll_history(engine):
        return [{key: value for key, value in roll.to_dict().items()
                 if key not in {"id", "campaign_id", "ts"}}
                for roll in engine.campaign.roll_log]

    path = str(tmp_path / "campaign.sqlite")
    with StateStore(path, enable_mirror=False) as store, core_bridge.python_gameplay_disabled():
        c = Scenario.from_dict(source).build_campaign(name, seed=seed)
        c.seed = seed
        c.deterministic = True
        c.play_source = "human"
        c.scenario_revision = store.upsert_scenario_version(name, source, source="play")
        store.create_campaign(c)
        pin = c.runtime.get("check", c.runtime)
        assert pin["kind"] == "checks" and pin["executor"] == core_bridge.RUST
        assert pin["spec"]["ruleset"] == name
        engine = Engine(c, store=store, roller=Roller(seed=seed))
        opening = deepcopy(projections(engine))
        with pytest.raises(EngineError):
            execute_action(dict(request, actor="absent", command_id="refusal"), engine)
        assert projections(engine) == opening
        assert not engine.campaign.roll_log
        before = deepcopy(engine.campaign.entities["bo"])
        played_before = deepcopy(engine.campaign.entities)
        original = core_bridge._call
        pauses = []

        def reopen(function, *args, **kwargs):
            report = original(function, *args, **kwargs)
            if report.get("status") == "waiting_roll":
                pauses.append(json.loads(json.dumps(report)))
                return pauses[-1]
            return report

        interrupted_draw = False
        try:
            with patch.object(engine.roller, "roll", side_effect=InterruptedError):
                result = execute_action(request, engine)
        except InterruptedError:
            interrupted_draw = True
        if interrupted_draw:
            interrupted = store.load_campaign(name)
            pending = (interrupted.procedure_state or {}).get("pending") or {}
            assert pending.get("kind") == "waiting_roll"
            assert not interrupted.roll_log and interrupted.entities == played_before
            paused_replay = replay_playthrough(store, name)
            assert paused_replay["ok"], paused_replay
            engine = Engine(interrupted, store=store, roller=Roller(seed=seed))
            with pytest.raises(EngineError, match="Waiting for the roll"):
                execute_action(dict(request, actor="bo", command_id="other"), engine)
            assert store.load_campaign(name).procedure_state["pending"]["kind"] == "waiting_roll"
            with patch.object(core_bridge, "_call", side_effect=reopen):
                result = execute_action(request, engine)
            assert len(pauses) == 1
            assert not (store.load_campaign(name).procedure_state or {}).get("pending")
        assert interrupted_draw is (name != "amber"), "only the rank comparison is deterministic"
        assert result["result"]["success"] is success
        assert result == expected
        assert projections(engine) == projections(historical)
        assert roll_history(engine) == roll_history(historical)
        committed_view = projections(engine)
        committed_history = roll_history(engine)

    with StateStore(path, enable_mirror=False) as store, core_bridge.python_gameplay_disabled():
        with patch.object(systems, "check_snapshot", side_effect=AssertionError):
            restored = Engine(store.load_campaign(name), store=store)
            assert restored.campaign.runtime == c.runtime
            assert restored.campaign.entities["bo"] == before
            assert execute_action(request, restored) == dict(result, duplicate=True)
            assert len(restored.campaign.roll_log) == 1
            assert projections(restored) == committed_view
            assert roll_history(restored) == committed_history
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
    profile = systems.profile_for(name, book=True)
    runtime = systems.resolve_runtime(name)
    assert runtime["kind"] == "procedures"
    legacy = pin_declarative_runtime(profile["kernels"], profile["revision"])
    old = Engine(scenario.build_campaign("old", pinned_runtime=legacy), roller=FakeRoller([face]))
    request = dict(type="kernel_action", actor="ada", action=action, target=target, command_id="first")
    execute_action(request, old)
    other = target or "ada"
    expected = {
        "effort": old.campaign.entities["ada"].data["kernel_resources"]["effort"],
        "guard": old.campaign.entities[other].data["kernel_resources"]["guard"],
        "hand": list(old.campaign.entities["ada"].data["kernel_hand"]),
        "other_hand": list(old.campaign.entities[other].data["kernel_hand"]),
        "resolve": old.campaign.entities[other].data["kernel_tracks"]["resolve"],
        "alarm": old.campaign.entities["ada"].data["kernel_tracks"]["alarm"],
        "resolve_self": old.campaign.entities["ada"].data["kernel_tracks"]["resolve"],
    }
    with (StateStore(enable_mirror=False) as store, core_bridge.python_gameplay_disabled(),
          patch("dmcore.kernels.resolve", side_effect=AssertionError)):
        campaign = scenario.build_campaign(name)
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller([face]))
        before = deepcopy(campaign.procedure_state)
        with pytest.raises(EngineError):
            execute_action(dict(request, target="absent", command_id="invalid"), engine)
        assert campaign.procedure_state == before or (
            (campaign.procedure_state or {}).get("zones") == (before or {}).get("zones")
        )
        result = execute_action(request, engine)
        values = engine.campaign.procedure_state["values"]
        zones = engine.campaign.procedure_state["zones"]
        assert values['["ada", "effort"]'] == expected["effort"]
        assert values.get(f'["{other}", "guard"]', 5) == expected["guard"]
        assert zones["ada/hand"] == expected["hand"]
        assert zones[f"{other}/hand"] == expected["other_hand"]
        assert values.get(f'["track", "{other}", "resolve"]', 2) == expected["resolve"]
        assert values.get('["track", "ada", "alarm"]', 0) == expected["alarm"]
        assert values.get('["track", "ada", "resolve"]', 2) == expected["resolve_self"]
        restored = Engine(store.load_campaign(name), store=store)
        assert execute_action(request, restored) == dict(result, duplicate=True)
        if action in ("interpret", "unravel"):
            with pytest.raises(EngineError):
                execute_action(dict(request, command_id="spent"), restored)
            assert store.load_campaign(name).procedure_state["zones"]["ada/hand"] == expected["hand"]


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


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
@pytest.mark.parametrize("seed,success", [(1, False), (5, True)])
def test_protocol_retrieve_interrupt_retry_reload_and_replay(name, seed, success):
    source = scene(name)
    source["party"][0].update(role="composer", attention=5, refresh_attention=5)
    source["quorum"] = {"opacity": 4, "cache": [{"id": "note", "text": "Read this"}]}
    with StateStore(enable_mirror=False) as store:
        campaign = Scenario.from_dict(source).build_campaign(name, seed=seed)
        campaign.seed = seed
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version(name, source, source="play")
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=seed))
        store.save(engine.campaign)
        request = dict(type="retrieve", actor="ada", command_id="attempt")
        original = deepcopy(engine.campaign.entities)
        with core_bridge.python_gameplay_disabled():
            with pytest.raises(EngineError):
                execute_action(dict(request, actor="absent", command_id="refusal"), engine)
            assert store.load_campaign(name).entities == original
            with patch.object(engine.roller, "roll", side_effect=InterruptedError), pytest.raises(InterruptedError):
                execute_action(request, engine)
            interrupted = store.load_campaign(name)
            assert interrupted.entities == original
            assert (interrupted.procedure_state or {}).get("pending", {}).get("kind") == "waiting_roll"
            paused_replay = replay_playthrough(store, name)
            assert paused_replay["ok"], paused_replay
            recovered = Engine(interrupted, store=store, roller=Roller(seed=seed))
            with pytest.raises(EngineError, match="Waiting for the roll"):
                execute_action(dict(type="pass", actor="bo", command_id="other"), recovered)
            assert store.load_campaign(name).entities == original
            assert store.load_campaign(name).procedure_state["pending"]["kind"] == "waiting_roll"
            result = execute_action(request, recovered)
            assert result["check"]["success"] is success
            saved = store.load_campaign(name)
            cache = saved.entities["__quorum__"].data.get("cache") or []
            ledger = saved.entities["__quorum__"].data.get("ledger") or []
            assert bool(cache) is not success
            assert any(row.get("id") == "note" for row in ledger) is success
            restored = Engine(saved, store=store)
            assert execute_action(request, restored) == dict(result, duplicate=True)
            replay = replay_playthrough(store, name)
            assert replay["ok"], replay
            again = store.load_campaign(name)
            assert bool(again.entities["__quorum__"].data.get("cache") or []) is not success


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
        original = deepcopy(engine.campaign.entities)
        with patch.object(engine.roller, "roll", side_effect=InterruptedError), pytest.raises(InterruptedError):
            execute_action(request, engine)
        interrupted = store.load_campaign(name)
        assert interrupted.entities == original
        assert (interrupted.procedure_state or {}).get("pending", {}).get("kind") == "waiting_roll"
        paused_replay = replay_playthrough(store, name)
        assert paused_replay["ok"], paused_replay
        recovered = Engine(interrupted, store=store, roller=Roller(seed=seed))
        with pytest.raises(EngineError, match="Waiting for the roll"):
            execute_action(dict(request, action="survey", target=None, command_id="other"), recovered)
        assert store.load_campaign(name).entities == original
        result = execute_action(request, recovered)
        assert result["hit"] is hit
        values = recovered.campaign.procedure_state["values"]
        assert values['["ada", "effort"]'] == 1
        assert values['["bo", "guard"]'] == (3 if hit else 5)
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


def test_failed_roll_continuation_keeps_the_same_command_id():
    """A draw error after a committed waiting_roll must not refuse that command."""
    from dmcore.session import replay_seated

    name = "dicebound"
    seed, dc = CASES[name][0]
    source = scene(name)
    with StateStore(enable_mirror=False) as store, core_bridge.python_gameplay_disabled():
        campaign = Scenario.from_dict(source).build_campaign(name, seed=seed)
        campaign.seed = seed
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version(name, source, source="play")
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=seed))
        request = dict(type="check", actor="ada", ability="Test", dc=dc, command_id="attempt")
        original = deepcopy(engine.campaign.entities)
        with patch.object(Engine, "finish_parked_roll", side_effect=EngineError("draw failed")):
            with pytest.raises(EngineError, match="draw failed"):
                execute_action(request, engine)
        paused = store.load_campaign(name)
        assert (paused.procedure_state or {}).get("pending", {}).get("kind") == "waiting_roll"
        assert paused.entities == original
        assert not paused.roll_log
        recovered = Engine(paused, store=store, roller=Roller(seed=seed))
        assert replay_seated(recovered, request) is None
        with pytest.raises(EngineError, match="Waiting for the roll"):
            execute_action(dict(request, actor="bo", command_id="other"), recovered)
        assert store.load_campaign(name).entities == original
        assert (store.load_campaign(name).procedure_state or {}).get("pending", {}).get("kind") == "waiting_roll"
        result = execute_action(request, recovered)
        assert result["result"]["success"] is True
        restored = Engine(store.load_campaign(name), store=store)
        assert execute_action(request, restored) == dict(result, duplicate=True)
        assert len(restored.campaign.roll_log) == 1
        replay = replay_playthrough(store, name)
        assert replay["ok"], replay


def _ask_then_roll_document():
    from dmcore.procedures import construct, document

    steady = construct(
        "steady", "Steady",
        [{"op": "set", "name": "steady", "type": "boolean", "value": {"lit": True}}],
    )
    ask = construct(
        "ask", "Ask",
        [
            {
                "op": "wait", "kind": "before", "procedure": "steady", "optional": True,
                "prompt": "Play before this step or pass.",
            },
            {
                "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum",
            },
        ],
    )
    ask["player_action"] = True
    ask["automation_level"] = "automated"
    return document([steady, ask], revision="ask-then-roll")


def _seat_ask_then_roll(store, key, *, doc=None):
    from pathlib import Path
    import tempfile

    overlay = tempfile.TemporaryDirectory()
    doc = doc or _ask_then_roll_document()
    with patch.object(systems, "OVERLAY_DIR", Path(overlay.name)):
        systems.save_profile({
            "id": "ask-then-roll", "name": "Ask then roll", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        body = {
            "id": key, "title": "Room", "ruleset": "ask-then-roll",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "ada", "name": "Ada", "hp": 10}],
            "facts": [],
        }
        campaign = Scenario.from_dict(body).build_campaign(key, seed=1)
        campaign.seed = 1
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version(key, body, source="play")
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=1))
        return engine, overlay


@pytest.mark.parametrize("choice,command_id", [
    ("play", "answer-play"),
    ("pass", "answer-pass"),
])
def test_paused_answer_resumes_the_original_command(choice, command_id):
    """A paused answer finishes that answer, not a reconstructed play."""
    key = f"ask-{choice}"
    with StateStore(enable_mirror=False) as store, core_bridge.python_gameplay_disabled():
        engine, overlay = _seat_ask_then_roll(store, key)
        try:
            started = execute_action({
                "type": "kernel_action", "actor": "ada", "action": "ask", "command_id": "ask-open",
            }, engine)
            assert started["outcome"]["id"] == "waiting"
            pending = engine.campaign.procedure_state["pending"]
            assert pending.get("kind") != "waiting_roll"
            engine.stop_at_roll_pause = True
            paused = execute_action({
                "type": "kernel_action", "actor": "ada", "action": choice, "command_id": command_id,
            }, engine)
            assert paused["outcome"]["id"] == "waiting"
            held = store.load_campaign(key).procedure_state["pending"]
            assert held["kind"] == "waiting_roll"
            saved = (held.get("resume") or {}).get("command") or {}
            assert saved.get("type") == "answer"
            assert saved.get("id") == command_id
            assert saved.get("facts") is not None
            assert saved.get("choice")
            seen = []
            supply = core_bridge._supply_faces

            def capture(result, roller, command, draws):
                seen.append(json.loads(json.dumps(command)))
                return supply(result, roller, command, draws)

            recovered = Engine(store.load_campaign(key), store=store, roller=Roller(seed=1))
            with patch.object(core_bridge, "_supply_faces", side_effect=capture):
                finished = execute_action({
                    "type": "kernel_action", "actor": "ada", "action": choice,
                    "command_id": command_id,
                }, recovered)
            assert seen and seen[0]["type"] == "answer"
            assert seen[0]["id"] == command_id
            assert seen[0].get("facts") is not None
            assert seen[0].get("choice") == saved.get("choice")
            log = (store.load_campaign(key).procedure_state or {}).get("command_log") or {}
            remembered = log.get(command_id) or {}
            request = remembered.get("request") or {}
            assert request.get("type") == "answer"
            assert request.get("id") == command_id
            assert "pending" not in (store.load_campaign(key).procedure_state or {})
            restored = Engine(store.load_campaign(key), store=store)
            assert execute_action({
                "type": "kernel_action", "actor": "ada", "action": choice, "command_id": command_id,
            }, restored) == dict(finished, duplicate=True)
            replay = replay_playthrough(store, key)
            assert replay["ok"], replay
        finally:
            overlay.cleanup()


def test_requirement_15_successive_draws_survive_restart_and_failed_settlement(tmp_path):
    """Keep the original die when a later draw or the final receipt fails."""
    doc = _ask_then_roll_document()
    ask = next(row for row in doc["procedures"] if row["id"] == "ask")
    ask["steps"].insert(2, {"op": "roll", "as": "second", "count": {"lit": 1},
                            "sides": 8, "mode": "sum"})
    key = "timing-draw-retry"
    path = tmp_path / "campaign.sqlite"
    request = dict(type="kernel_action", actor="ada", action="play", command_id="play")
    expected = Roller(seed=1)
    first, second = expected.roll("1d6"), expected.roll("1d8")
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            engine, overlay = _seat_ask_then_roll(store, key, doc=doc)
            execute_action(dict(type="kernel_action", actor="ada", action="ask", command_id="open"), engine)
            original = deepcopy(engine.campaign.entities)
            source_roll = engine.roller.roll

            def interrupted(formula):
                if formula == "1d8":
                    raise InterruptedError("second die unavailable")
                return source_roll(formula)

            with (patch.object(engine.roller, "roll", side_effect=interrupted) as draw,
                  pytest.raises(InterruptedError, match="second die unavailable")):
                execute_action(request, engine)
            assert [call.args[0] for call in draw.call_args_list] == ["1d6", "1d8"]
            parked = store.load_campaign(key)
            assert parked.procedure_state["pending"]["roll_journal"]["draws"][0]["dice"] == list(first.dice)
            assert parked.entities == original
            assert not parked.roll_log

        with overlay, StateStore(str(path), enable_mirror=False) as store:
            restored = Engine(store.load_campaign(key), store=store)
            before_refusal = deepcopy(restored.campaign.procedure_state)
            with pytest.raises(EngineError, match="command payload conflict"):
                execute_action(dict(request, actor="bo"), restored)
            assert store.load_campaign(key).procedure_state == before_refusal
            with (patch.object(restored.roller, "roll", wraps=restored.roller.roll) as draw,
                  patch.object(store, "finish_waiting_step", side_effect=OSError("receipt unavailable")),
                  pytest.raises(OSError, match="receipt unavailable")):
                execute_action(request, restored)
            assert [call.args[0] for call in draw.call_args_list] == ["1d8"]
            parked = store.load_campaign(key)
            journal = parked.procedure_state["pending"]["roll_journal"]
            assert [row["dice"] for row in journal["draws"]] == [list(first.dice), list(second.dice)]
            assert parked.entities == original
            assert not parked.roll_log
            paused_replay = replay_playthrough(store, key)
            assert paused_replay["ok"], paused_replay

            resumed = Engine(parked, store=store)
            with patch.object(resumed.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                result = execute_action(request, resumed)
                assert result["outcome"]["id"] == "resolved"
                assert execute_action(request, resumed) == dict(result, duplicate=True)
            assert [roll.dice for roll in resumed.campaign.roll_log] == [list(first.dice), list(second.dice)]
            assert resumed.roller.roll("1d20") == expected.roll("1d20")
            replay = replay_playthrough(store, key)
            assert replay["ok"], replay


def test_requirement_15_direct_rust_kernel_uses_the_same_parked_command(tmp_path):
    name = "lantern-struggle"
    source = scene(name)
    path = tmp_path / "direct.sqlite"
    request = dict(actor="ada", action_id="strike", target="bo", command_id="direct-strike")
    # A new table plays the Lantern procedures. A saved kernel pin keeps this route.
    profile = systems.profile_for(name, book=True)
    kernel = pin_declarative_runtime(profile["kernels"], profile["revision"], executor="rust")
    with core_bridge.python_gameplay_disabled():
        with StateStore(str(path), enable_mirror=False) as store:
            campaign = Scenario.from_dict(source).build_campaign(name, seed=5, pinned_runtime=kernel)
            campaign.seed = 5
            campaign.deterministic = True
            campaign.play_source = "human"
            campaign.scenario_revision = store.upsert_scenario_version(name, source, source="play")
            store.create_campaign(campaign)
            engine = Engine(campaign, store=store, roller=Roller(seed=5))
            old = deepcopy(engine.campaign.entities)
            with (patch.object(engine.roller, "roll", side_effect=InterruptedError),
                  pytest.raises(InterruptedError)):
                engine.kernel_action(**request)
            saved = store.load_campaign(name)
            assert saved.entities == old
            assert saved.procedure_state["pending"]["route"] == "kernel"

        with StateStore(str(path), enable_mirror=False) as store:
            engine = Engine(store.load_campaign(name), store=store)
            result = engine.kernel_action(**request)
            assert result["hit"] is True
            assert result["balances"]["ada"]["effort"] == 1
            with patch.object(engine.roller, "roll", side_effect=AssertionError("unexpected redraw")):
                assert engine.kernel_action(**request) == dict(result, duplicate=True)
            assert len(store.load_campaign(name).roll_log) == 1
            replay = replay_playthrough(store, name)
            assert replay["ok"], replay


def test_paused_play_keeps_the_original_command_identity():
    """A paused play finishes with the original id, inputs, target, and facts."""
    from pathlib import Path

    shipped = Path(__file__).resolve().parents[1] / "rulesets"
    key = "bell-resume"
    seed = 9
    scene = {
        "id": key, "title": "Belfry", "ruleset": "ash-ledger",
        "starting_location": "hall", "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": name, "name": name.title(), "hp": 10} for name in ("ada", "bo")],
    }
    with (StateStore(enable_mirror=False) as store, core_bridge.python_gameplay_disabled(),
          patch.object(systems, "OVERLAY_DIR", shipped)):
        campaign = Scenario.from_dict(scene).build_campaign(key, seed=seed)
        campaign.seed = seed
        campaign.deterministic = True
        campaign.play_source = "human"
        campaign.scenario_revision = store.upsert_scenario_version(key, scene, source="play")
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=Roller(seed=seed))
        spec = {"type": "kernel_action", "actor": "ada", "action": "check-1", "command_id": "ring"}
        engine.stop_at_roll_pause = True
        paused = execute_action(spec, engine)
        assert paused["outcome"]["id"] == "waiting"
        held = store.load_campaign(key).procedure_state["pending"]
        saved = (held.get("resume") or {}).get("command") or {}
        assert saved.get("type") == "play"
        assert saved.get("id") == "ring"
        assert saved.get("procedure") == "check-1"
        assert saved.get("actor") == "ada"
        assert "inputs" in saved
        assert saved.get("facts") is not None
        seen = []
        supply = core_bridge._supply_faces

        def capture(result, roller, command, draws):
            seen.append(json.loads(json.dumps(command)))
            return supply(result, roller, command, draws)

        recovered = Engine(store.load_campaign(key), store=store, roller=Roller(seed=seed))
        with patch.object(core_bridge, "_supply_faces", side_effect=capture):
            finished = execute_action(spec, recovered)
        assert seen and seen[0]["type"] == "play"
        assert seen[0]["id"] == "ring"
        assert seen[0].get("inputs") == saved.get("inputs")
        assert seen[0].get("facts") == saved.get("facts")
        log = (store.load_campaign(key).procedure_state or {}).get("command_log") or {}
        request = (log.get("ring") or {}).get("request") or {}
        assert request.get("type") == "play"
        assert request.get("id") == "ring"
        restored = Engine(store.load_campaign(key), store=store)
        assert execute_action(spec, restored) == dict(finished, duplicate=True)
        replay = replay_playthrough(store, key)
        assert replay["ok"], replay


def test_finish_parked_procedure_uses_the_saved_cancel_command():
    """Resume stamps the saved cancel command, not a reconstructed play.

    Cancelling a before window drops the play before a roll. This parks a real
    waiting_roll, then finishes with the cancel command that window cancel
    submits, so complete_command cannot rebuild a play.
    """
    key = "ask-cancel"
    command_id = "cancel-roll"
    with StateStore(enable_mirror=False) as store, core_bridge.python_gameplay_disabled():
        engine, overlay = _seat_ask_then_roll(store, key)
        try:
            execute_action({
                "type": "kernel_action", "actor": "ada", "action": "ask", "command_id": "ask-open",
            }, engine)
            before_cancel = deepcopy(engine.campaign.entities)
            cancelled = execute_action({
                "type": "kernel_action", "actor": "ada", "action": "cancel",
                "command_id": "cancel-window",
            }, engine)
            assert cancelled["outcome"]["id"] == "cancelled"
            assert engine.campaign.entities == before_cancel
            assert not engine.campaign.roll_log

            engine, overlay_again = _seat_ask_then_roll(store, key + "-roll")
            overlay.cleanup()
            overlay = overlay_again
            execute_action({
                "type": "kernel_action", "actor": "ada", "action": "ask", "command_id": "ask-open",
            }, engine)
            engine.stop_at_roll_pause = True
            execute_action({
                "type": "kernel_action", "actor": "ada", "action": "pass", "command_id": "pass-open",
            }, engine)
            recovered = Engine(store.load_campaign(key + "-roll"), store=store, roller=Roller(seed=1))
            pending = recovered.campaign.procedure_state["pending"]
            assert pending["kind"] == "waiting_roll"
            saved = dict((pending.get("resume") or {}).get("command") or {})
            cancel = {
                "schema": saved.get("schema") or 1,
                "type": "cancel",
                "id": command_id,
                "actor": "ada",
                "choice": {"option": "cancel", "actor": "ada"},
                "facts": list(saved.get("facts") or []),
            }
            pending["resume"]["command"] = cancel
            seen = []
            supply = core_bridge._supply_faces

            def capture(result, roller, command, draws):
                seen.append(json.loads(json.dumps(command)))
                return supply(result, roller, command, draws)

            with patch.object(core_bridge, "_supply_faces", side_effect=capture):
                recovered.finish_parked_roll()
            assert seen and seen[0]["type"] == "cancel"
            assert seen[0]["id"] == command_id
            assert seen[0].get("facts") is not None
            log = (store.load_campaign(key + "-roll").procedure_state or {}).get("command_log") or {}
            request = (log.get(command_id) or {}).get("request") or {}
            assert request.get("type") == "cancel"
            assert request.get("id") == command_id
        finally:
            overlay.cleanup()
