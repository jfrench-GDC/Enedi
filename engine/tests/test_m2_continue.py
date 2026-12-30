"""Requirement 15: a live roll waits, one press settles it, and a restart keeps the turn."""
from pathlib import Path

import pytest

from dmcore import serve
from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app

SCENARIOS = Path(__file__).parent / "python_games" / "scenarios"
WAIT = "Waiting for the roll"


def _open(name, db, replies=(), *, manual=False):
    return build_app(str(SCENARIOS / f"{name}.yaml"), db=str(db), campaign_id="wait",
                     provider=ScriptedProvider(list(replies)), seed=11, token="wait",
                     manual=manual, force=True)


def _checks(app, count):
    sheet = app._pc().data
    rated = next(sheet[key] for key in ("modifiers", "attributes", "stats", "skills", "proficiency")
                 if sheet.get(key))
    ability = next(iter(rated))
    return [{"type": "check", "actor": app._pc().id, "ability": ability, "dc": 10,
             "purpose": f"step {n}"}
            for n in range(count)]


def _checked(app):
    return app.engine.campaign.roll_log


def test_requirement_15_a_restart_keeps_the_rest_of_a_parked_turn(tmp_path):
    db = tmp_path / "turn.db"
    app = _open("ember_hollow", db)
    actions = _checks(app, 3)
    app.session.gm.provider = app.session.provider = ScriptedProvider(
        [{"narration": "", "actions": actions}])
    state = app.commit_action(serve.App.turn, "I test the door, the lock and the hinge.")
    assert state["waiting"] == WAIT and state["roll_continue"]
    assert not _checked(app)
    app.store.close()

    again = _open("ember_hollow", db, ["The hinge gives."])
    state = again.state_payload()
    assert state["waiting"] == WAIT and state["roll_continue"]
    for settled in (1, 2, 3):
        ok, err, state = again.commit_action(serve.App.run_act, {"type": "continue_roll"})
        assert ok, err
        assert len(_checked(again)) == settled, "one press settles one roll"
        assert bool(state["roll_continue"]) is (settled < 3)
    assert again.last_held_turn is None
    spoken = [row["text"] for row in again.transcript if row.get("role") == "gm"]
    assert "The hinge gives." in spoken[-1]
    ok, err, _ = again.commit_action(serve.App.run_act, {"type": "continue_roll"})
    assert not ok and err == "No roll is waiting"
    assert len(_checked(again)) == 3
    again.store.close()

    last = _open("ember_hollow", db)
    assert last.last_held_turn is None and not last.state_payload()["waiting"]
    last.store.close()


@pytest.mark.parametrize("name", [
    "ember_hollow", "the_haunting", "vampire_smoke", "year_zero_smoke", "nightmare_dicebound",
])
def test_requirement_15_each_shipped_table_can_go_on_after_its_first_roll(name, tmp_path):
    app = _open(name, tmp_path / "first.db")
    spec = {"type": "roll_round"} if name == "nightmare_dicebound" else _checks(app, 1)[0]
    ok, err, state = app.commit_action(serve.App.run_act, spec)
    assert ok, err
    assert state["waiting"] == WAIT and state["roll_continue"] is True
    ok, err, state = app.commit_action(serve.App.run_act, {"type": "continue_roll"})
    assert ok, err
    assert not state["waiting"] and state["roll_continue"] is False
    app.store.close()


def test_requirement_15_the_gm_continues_a_foe_and_another_seat_does_not(tmp_path):
    app = _open("ember_hollow", tmp_path / "foe.db", manual=True)
    ada = app._pc().id
    foe = next(row.id for row in app.engine.campaign.entities.values() if row.kind == "enemy")
    app.engine.campaign.procedure_state = {"pending": {
        "kind": "waiting_roll", "route": "attack", "actor": foe, "decision": "d",
        "spec": {"type": "attack", "actor": foe, "target": ada},
    }}
    pending = app.engine.campaign.procedure_state["pending"]
    serve._request_ctx.seat, serve._request_ctx.gm = ada, False
    assert not app._may_continue(pending)
    assert app.state_payload()["roll_continue"] is False
    ok, err, _ = app.run_act({"type": "continue_roll"}, player_only=True)
    assert not ok and err == "Waiting for the acting player"
    serve._request_ctx.gm = True
    assert app._may_continue(pending)
    app.store.close()
