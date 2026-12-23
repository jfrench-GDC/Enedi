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


@pytest.mark.parametrize("name", ["fate", "contextbound"])
@pytest.mark.parametrize("purpose,invokes,price", [("invoke", 0, 1), ("reroll", 0, 1),
                                                  ("plus2", 0, 1), ("overcome", 2, 2)])
def test_seated_check_cost_is_atomic_and_replays_only_for_the_actor(name, purpose, invokes, price, tmp_path):
    source = scene(name)
    for row in source["party"]:
        row["fate_points"] = price
    path = str(tmp_path / "paid.db")
    request = dict(type="check", actor="ada", ability="Test", purpose=purpose,
                   invokes=invokes, dc=3, command_id="paid")
    with core_bridge.python_gameplay_disabled():
        with StateStore(path, enable_mirror=False) as store:
            campaign = Scenario.from_dict(source).build_campaign(name, seed=7)
            campaign.seed = 7
            campaign.deterministic = True
            campaign.scenario_revision = store.upsert_scenario_version(name, source, source="play")
            store.create_campaign(campaign)
            engine = Engine(campaign, store=store, roller=Roller(seed=7))
            before = engine.roller.capture()
            with patch.object(store, "commit_play_step", side_effect=OSError("interrupted commit")):
                with pytest.raises(OSError):
                    execute_action(request, engine)
            assert engine.roller.capture() == before
            assert engine.campaign.entities["ada"].data["fate_points"] == price
            assert store.load_campaign(name).entities["ada"].data["fate_points"] == price
            assert store.load_action_log(name) == []
            result = execute_action(request, engine)
            assert engine.campaign.entities["ada"].data["fate_points"] == 0
            assert engine.campaign.entities["bo"].data["fate_points"] == price
        with StateStore(path, enable_mirror=False) as store:
            restored = Engine(store.load_campaign(name), store=store)
            assert restored.campaign.entities["ada"].data["fate_points"] == 0
            before = restored.roller.capture()
            assert execute_action(request, restored) == dict(result, duplicate=True)
            for _ in range(2):
                with pytest.raises(EngineError, match="fate point"):
                    execute_action(dict(request, command_id="empty"), restored)
            assert restored.roller.capture() == before
            assert len(store.load_action_log(name)) == 2
            replay = replay_playthrough(store, name)
            assert replay["ok"], replay


@pytest.mark.parametrize("name", ["fate", "contextbound"])
def test_seated_desk_cannot_charge_another_player_or_repeat_an_invocation(name, tmp_path):
    from dmcore import serve
    from dmcore.provider import ScriptedProvider

    source = scene(name)
    for row in source["party"]:
        row["fate_points"] = 2
    book = Scenario.from_dict(source)
    with (StateStore(str(tmp_path / "desk.db"), enable_mirror=False) as store,
          core_bridge.python_gameplay_disabled(),
          patch.object(serve._request_ctx, "seat", "ada", create=True),
          patch.object(serve._request_ctx, "gm", False, create=True)):
        campaign = book.build_campaign(name, seed=7)
        store.create_campaign(campaign)
        host = Engine(campaign, store=store, roller=Roller(seed=7))
        app = serve.App(book, host, store, ScriptedProvider([]), "local", name, manual=True)
        request = dict(type="check", actor="bo", ability="Test", purpose="invoke",
                       command_id="once", invokes=50)
        for _ in range(2):
            ok, error, view = app.run_act(request, player_only=True)
            assert ok, error
            assert view["seat"] == "ada"
            saved = store.load_campaign(name)
            assert saved.entities["ada"].data["fate_points"] == 1
            assert saved.entities["bo"].data["fate_points"] == 2
            assert len(saved.roll_log) == 1
            assert len(store.load_action_log(name)) == 1


def test_older_check_pin_keeps_the_original_desk_payment(tmp_path):
    from dmcore import serve
    from dmcore.provider import ScriptedProvider
    from dmcore.state import _spec_digest

    source = scene("fate")
    source["party"][0]["fate_points"] = 2
    book = Scenario.from_dict(source)
    pin = systems.check_snapshot("fate")
    del pin["spec"]["seated_cost"]
    pin["digest"] = _spec_digest(pin["spec"])
    with (StateStore(str(tmp_path / "old.db"), enable_mirror=False) as store,
          patch.object(serve._request_ctx, "seat", "ada", create=True),
          patch.object(serve._request_ctx, "gm", False, create=True)):
        campaign = book.build_campaign("old", seed=7, pinned_runtime=pin)
        store.create_campaign(campaign)
        host = Engine(store.load_campaign("old"), store=store, roller=Roller(seed=7))
        assert not host.has_seated_cost
        app = serve.App(book, host, store, ScriptedProvider([]), "local", "old", manual=True)
        ok, error, _ = app.run_act(dict(type="check", ability="Test", purpose="invoke", dc=2))
        assert ok, error
        saved = store.load_campaign("old")
        assert saved.entities["ada"].data["fate_points"] == 1
        assert saved.runtime == pin


def test_two_engines_retry_one_paid_command_on_the_same_store(tmp_path):
    from concurrent.futures import ThreadPoolExecutor
    from threading import Barrier

    source = scene("fate")
    source["party"][0]["fate_points"] = 2
    request = dict(type="check", actor="ada", ability="Test", purpose="invoke",
                   dc=3, command_id="shared")
    ready = Barrier(2)
    with StateStore(str(tmp_path / "shared.db"), enable_mirror=False) as store:
        campaign = Scenario.from_dict(source).build_campaign("shared", seed=7)
        store.create_campaign(campaign)

        def retry():
            engine = Engine(store.load_campaign("shared"), store=store, roller=Roller(seed=7))
            ready.wait(timeout=10)
            return execute_action(request, engine)

        # The compatibility switch is process-wide. Hold it until both workers exit.
        with core_bridge.python_gameplay_disabled(), ThreadPoolExecutor(max_workers=2) as workers:
            attempts = [workers.submit(retry) for _ in range(2)]
            first, second = sorted((attempt.result() for attempt in attempts),
                                   key=lambda row: bool(row.get("duplicate")))
        assert not first.get("duplicate")
        assert second == dict(first, duplicate=True)
        saved = store.load_campaign("shared")
        assert saved.entities["ada"].data["fate_points"] == 1
        assert len(saved.roll_log) == len(store.load_action_log("shared")) == 1


@pytest.mark.parametrize("name", MODES)
def test_guest_retry_and_next_turn_after_reopening_the_database(name, tmp_path):
    from dmcore import serve
    from dmcore.provider import ScriptedProvider

    def desk(store, host):
        return serve.App(book, host, store, ScriptedProvider([]), "local", name, manual=True)

    def views(app):
        result = {}
        for seat in ("ada", "bo"):
            with patch.object(serve._request_ctx, "seat", seat, create=True):
                view = app.state_payload()
                assert view["seat"] == seat
                assert ("private soundings" in json.dumps(view)) == (seat == "ada")
                result[seat] = {k: view[k] for k in ("facts", "journal", "scene", "system", "pc", "hand")}
        return result

    path = str(tmp_path / "turns.db")
    book = Scenario.from_dict(scene(name))
    request = dict(type="check", ability="Test", actor="bo", command_id="first")
    with (core_bridge.python_gameplay_disabled(),
          patch.object(serve._request_ctx, "seat", "ada", create=True),
          patch.object(serve._request_ctx, "gm", False, create=True)):
        with StateStore(path, enable_mirror=False) as store:
            campaign = book.build_campaign(name, seed=5)
            campaign.seed = 5
            campaign.deterministic = True
            store.create_campaign(campaign)
            host = Engine(campaign, store=store, roller=Roller(seed=5))
            host.record_fact("note", "private soundings", known_by=["ada"])
            app = desk(store, host)
            ok, error, _ = app.run_act(request, player_only=True)
            assert ok, error
            assert [r.actor for r in campaign.roll_log] == ["ada"]
            expected = views(app)
            state = host.roller.capture()
            history = store.load_action_log(name)
            assert len(history) == 1
            control = Engine(deepcopy(campaign), roller=Roller(seed=5))
            control.roller.restore(state)
            next_spec = dict(history[0]["spec"], actor="bo", command_id="second")
            execute_action(next_spec, control)

        with StateStore(path, enable_mirror=False) as store:
            host = Engine(store.load_campaign(name), store=store)
            app = desk(store, host)
            assert views(app) == expected
            ok, error, _ = app.run_act(request, player_only=True)
            assert ok, error
            assert views(app) == expected
            assert host.roller.capture() == state
            assert store.load_action_log(name) == history
            with patch.object(serve._request_ctx, "seat", "bo"):
                ok, error, _ = app.run_act(dict(request, actor="ada", command_id="second"), player_only=True)
                assert ok, error
            saved = store.load_campaign(name)
            assert [r.actor for r in saved.roll_log] == ["ada", "bo"]
            assert len(store.load_action_log(name)) == 2
            assert saved.roller_state == control.roller.capture()
            for field in ("formula", "total", "dice", "modifier", "purpose", "outcome"):
                assert getattr(saved.roll_log[-1], field) == getattr(control.campaign.roll_log[-1], field)
            views(app)


@pytest.mark.parametrize("action,outcome,track,current", [
    ("interpret", "win", "resolve", 1), ("unravel", "loss", "alarm", 1),
])
def test_card_offers_and_commitments_are_private_after_restart(action, outcome, track, current, tmp_path):
    from dmcore import serve
    from dmcore.provider import ScriptedProvider

    name = "lantern-struggle"
    book = Scenario.from_dict(scene(name))
    path = str(tmp_path / "cards.db")
    command = dict(type="kernel_action", actor="bo", action=action, target="bo", command_id="play")

    def desk(store, campaign):
        return serve.App(book, Engine(campaign, store=store), store, ScriptedProvider([]),
                         "local", name, manual=True)

    def blocked(view):
        return next(row["blocked"] for row in view["authored"]["actions"] if row["id"] == action)

    def verify_views(app):
        view = app.state_payload()
        assert "tangled_mark" not in json.dumps(view)
        assert not view["authored"]["hand"]
        assert blocked(view) == "Card is not in hand"
        with patch.object(serve._request_ctx, "seat", "bo"):
            other = app.state_payload()
            assert [card["id"] for card in other["authored"]["hand"]] == ["tangled_mark"]
            assert blocked(other) == "Card is not in hand"

    with (core_bridge.python_gameplay_disabled(),
          patch("dmcore.kernels.cost_block", side_effect=AssertionError),
          patch("dmcore.kernels.resolve", side_effect=AssertionError),
          patch.object(serve._request_ctx, "seat", "ada", create=True),
          patch.object(serve._request_ctx, "gm", False, create=True)):
        with StateStore(path, enable_mirror=False) as store:
            campaign = book.build_campaign(name, seed=5)
            campaign.entities["bo"].data["kernel_hand"] = ["tangled_mark"]
            store.create_campaign(campaign)
            app = desk(store, campaign)
            with patch.object(core_bridge, "rust_available", return_value=False):
                assert blocked(app.state_payload()) == "EXECUTOR_UNAVAILABLE"
            assert not blocked(app.state_payload())
            for target, field, value, reason in [
                ("bo", "hidden", True, "No available target"),
                ("ada", "kernel_resources", {"effort": 0, "guard": 5}, "Not enough resources"),
            ]:
                initial = deepcopy(campaign.entities[target].data)
                campaign.entities[target].data[field] = value
                try:
                    assert blocked(app.state_payload()) == reason
                    denied = dict(command, command_id=field)
                    ok, error, _ = app.run_act(denied, player_only=True)
                    assert not ok, error
                    assert campaign.entities["ada"].data["kernel_hand"] == ["lantern_notes"]
                finally:
                    campaign.entities[target].data = initial
            assert not blocked(app.state_payload())
            ok, error, view = app.run_act(command, player_only=True)
            assert ok, error
            assert view["transcript"][-1]["meta"]["outcome"]["id"] == outcome
            verify_views(app)
        with StateStore(path, enable_mirror=False) as store:
            app = desk(store, store.load_campaign(name))
            verify_views(app)
            assert app.run_act(command, player_only=True)[0]
            assert [entry["ok"] for entry in store.load_action_log(name)] == [False, False, True]
            assert not app.run_act(dict(command, command_id="spent"), player_only=True)[0]
            verify_views(app)
            saved = store.load_campaign(name)
            assert saved.entities["ada"].data["kernel_resources"]["effort"] == 1
            assert saved.entities["bo"].data["kernel_resources"]["effort"] == 2
            assert saved.entities["bo"].data["kernel_tracks"][track] == current


@pytest.mark.parametrize("name,role,price", [
    ("quorum", "composer", 0), ("quorum", "scout", 1),
    ("relay-compact", "composer", 3), ("relay-compact", "scout", 1),
])
def test_pinned_move_price_and_discount_survive_refusal_and_restart(name, role, price, tmp_path):
    source = scene(name)
    for seat in source["party"]:
        seat.update(role=role, attention=4, refresh_attention=4)
    request = dict(type="propose", actor="ada", id="mark", text="Read the tide.",
                   gap=True, command_id="once")
    path = str(tmp_path / "terms.db")
    with (core_bridge.python_gameplay_disabled(),
          patch("dmcore.engines.quorum.attention_cost", side_effect=AssertionError),
          patch("dmcore.engines.quorum.attention_discount", side_effect=AssertionError)):
        with StateStore(path, enable_mirror=False) as store:
            campaign = Scenario.from_dict(source).build_campaign(name, seed=7)
            store.create_campaign(campaign)
            host = Engine(campaign, store=store)
            stored = store.load_campaign(name).entities["ada"].data
            before = deepcopy(campaign.entities["ada"].data)
            with pytest.raises(EngineError, match="warrant text"):
                execute_action(dict(request, text="", command_id="invalid"), host)
            assert campaign.entities["ada"].data == before
            with patch.object(store, "commit_play_step", side_effect=OSError("save failed")):
                with pytest.raises(OSError):
                    execute_action(request, host)
            assert campaign.entities["ada"].data == before
            assert store.load_campaign(name).entities["ada"].data == stored
            accepted = execute_action(request, host)
            assert accepted.get("attention_spent", 0) == price
        with StateStore(path, enable_mirror=False) as store:
            restored = Engine(store.load_campaign(name), store=store)
            assert execute_action(request, restored) == dict(accepted, duplicate=True)
            data = restored.campaign.entities["ada"].data
            assert data["attention"] == 4 - price
            assert bool(data.get("quorum_free_propose_used")) == (role == (
                "composer" if name == "quorum" else "scout"))
            assert restored.campaign.entities["bo"].data["attention"] == 4
            execute_action(dict(type="pass", actor="bo", command_id="close"), restored)
            seat = store.load_campaign(name).entities["ada"].data
            assert not seat.get("quorum_free_propose_used")
            # Closing a pulse resets the role discount, leaving the paid balance alone.
            assert seat["attention"] == 4 - price
            retry = dict(request, command_id="next-pulse", id="second")
            if 4 - price < price:
                with pytest.raises(EngineError, match="needs 3 Attention"):
                    execute_action(retry, restored)
                assert store.load_campaign(name).entities["ada"].data == seat
            else:
                assert execute_action(retry, restored).get("attention_spent", 0) == price
                assert store.load_campaign(name).entities["ada"].data["attention"] == 4 - 2 * price


@pytest.mark.parametrize("field,action", [("tide", "wait"), ("reaction", "search")])
def test_move_terms_use_only_bound_fields_and_never_accept_client_prices(field, action):
    spec = {"field": field, "currency": "Depth", "role_field": "post", "roles": ["pilot", "crew"],
            "default_role": "crew", "used_fields": {action: "spent"},
            "moves": [{"id": action, "cost": {"Depth": 3}, "discounts": {"pilot": 2}}]}
    snapshot = {"action_binding": {"kind": "move_payment", "actor": "ada", "spec": spec,
                                   "sheet": {"post": "pilot", field: 4, "untouched": 8}}}
    command = {"type": "play", "actor": "ada", "action": action, "id": "pay"}
    with core_bridge.python_gameplay_disabled():
        for changes in ({"actor": "bo"}, {"action": "unknown"}, {"inputs": {"cost": 0}}):
            with pytest.raises(ValueError):
                core_bridge.apply_command("rust", snapshot, dict(command, **changes))
        for collision in (field, "post", "untouched"):
            invalid = deepcopy(snapshot)
            invalid["action_binding"]["spec"]["used_fields"][action] = collision
            with pytest.raises(ValueError, match="Invalid discount marker"):
                core_bridge.apply_command("rust", invalid, command)
        first = core_bridge.apply_command("rust", snapshot, command)
        assert first["receipt"]["result"]["reset"] == {"spent": False}
        assert first["receipt"]["result"]["changes"] == {field: 3, "spent": True}
        assert core_bridge.replay_logged(snapshot, first["command_log"])["ok"]
        second = core_bridge.apply_command("rust", first["session"], dict(command, id="next"))
        assert second["receipt"]["result"]["changes"] == {field: 0}
        assert second["session"]["action_binding"]["sheet"]["untouched"] == 8
        with pytest.raises(ValueError, match="needs 3 Depth"):
            core_bridge.apply_command("rust", second["session"], dict(command, id="empty"))


def test_pinned_move_priority_is_stable_and_preserves_unrelated_slots(tmp_path):
    path = str(tmp_path / "priority.db")
    book = Scenario.from_dict(scene("relay-compact"))
    with StateStore(path, enable_mirror=False) as store:
        store.create_campaign(book.build_campaign("batch", seed=7))
    with (StateStore(path, enable_mirror=False) as store,
          core_bridge.python_gameplay_disabled(),
          patch("dmcore.engines.quorum.sort_moves", side_effect=AssertionError)):
        host = Engine(store.load_campaign("batch"), store=store)
        batch = [{"type": key, "private": i} for i, key in enumerate(
            ("challenge", "look", "propose", "move", "challenge", "propose"))]
        ordered = host.order_quorum_actions(batch)
        assert [row["private"] for row in ordered] == [2, 1, 5, 3, 0, 4]
        assert ordered[1] is batch[1] and ordered[3] is batch[3]
        assert core_bridge.move_order([{"id": "challenge"}, {"id": "propose"}], batch) == [
            batch[i] for i in (0, 1, 4, 3, 2, 5)]
        with pytest.raises(ValueError, match="Duplicate move"):
            core_bridge.move_order([{"id": "look"}, {"id": "look"}], batch)


@pytest.mark.parametrize("name", ["quorum", "relay-compact"])
def test_pre_payment_protocol_snapshot_keeps_its_move_evaluator(name):
    from dmcore.engines import quorum
    from dmcore.state import _spec_digest

    source = scene(name)
    source["party"][0].update(role="scout", attention=4)
    book = Scenario.from_dict(source)
    pin = book.build_campaign("template").runtime
    checks = pin.get("check", pin)
    del checks["spec"]["move_payment"]
    checks["spec"].pop("ordered_moves", None)
    checks["digest"] = _spec_digest(checks["spec"])
    if "check" in pin:
        pin = pin_declarative_runtime(pin["spec"], pin["revision"], check=checks)
    with (StateStore(enable_mirror=False) as store,
          patch.object(core_bridge, "move_payment", side_effect=AssertionError),
          patch.object(core_bridge, "move_order", side_effect=AssertionError),
          patch.object(quorum, "attention_cost", wraps=quorum.attention_cost) as cost):
        campaign = book.build_campaign("older", pinned_runtime=pin)
        store.create_campaign(campaign)
        host = Engine(store.load_campaign("older"), store=store)
        host.order_quorum_actions([{"type": "challenge"}, {"type": "propose"}])
        accepted = execute_action(dict(type="propose", actor="ada", text="Read the tide.",
                                       gap=True, command_id="legacy"), host)
        cost.assert_called_once()
        assert accepted["attention_spent"] == 1
        assert store.load_campaign("older").runtime == pin
