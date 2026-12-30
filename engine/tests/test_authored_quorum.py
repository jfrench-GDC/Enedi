import json
from copy import deepcopy
from pathlib import Path

import pytest

from dmcore import kernels, systems
from dmcore.engine import Engine, EngineError
from dmcore.provider import build_provider
from dmcore.scenario import Scenario, load_scenario
from dmcore.serve import build_app
from dmcore.session import Session


@pytest.fixture
def variant(tmp_path, monkeypatch):
    monkeypatch.setattr(systems, "OVERLAY_DIR", tmp_path / "overlays")
    spec = kernels.protocol_starter()
    protocol = spec["protocol"]
    moves = protocol["moves"]
    propose = next(row for row in moves if row["id"] == "propose")
    propose.update(cost={"Attention": 3}, discounts={"scout": 2})
    moves.insert(0, moves.pop(moves.index(propose)))
    next(row for row in moves if row["id"] == "retrieve")["cost"]["Attention"] = 2
    protocol["win"].update(min_seals=1, max_open_challenges=0)
    protocol["lose"].update(ticks_lte=2, drift_gte=2)
    profile = systems.save_profile({"name": "Relay Compact", "family": "blank", "kernels": spec})
    doc = {
        "id": "relay-compact",
        "ruleset": profile["id"],
        "starting_location": "relay",
        "locations": [{"id": "relay"}],
        "party": [{"id": "pc", "name": "Scout", "role": "scout", "attention": 2},
                  {"id": "wing", "name": "Wing", "role": "composer", "attention": 3}],
        "quorum": {"ticks": 6, "opacity": 1, "max_drift": 9,
                   "cache": [{"id": "arrival.vector", "text": "Bearing 041"}]},
        "facts": [{"id": "relay.status", "text": "Relay online"}],
        "objectives": [{"name": "Lock the Frame"}],
    }
    return profile, doc


def test_protocol_catalog_and_profile_validation(variant):
    profile, _ = variant
    catalog = systems.rulesets_payload()["kernel_catalog"]
    assert kernels.PROTOCOL_HOST in catalog["hosts"]
    assert set(catalog["protocols"][kernels.PROTOCOL_HOST]["roles"]) == {"composer", "critic", "scout"}
    template = catalog["templates"][kernels.PROTOCOL_HOST]
    assert kernels.validate(template) == template
    with pytest.raises(ValueError, match="requires a campaign"):
        kernels.preview(template, "seal")
    assert profile["engine"] and profile["quorum"] and profile["runtime_status"] == "declarative"
    assert profile["family"] == profile["sheet"] == "quorum"
    blocks = {row["id"] for row in systems.component_catalog(profile)}
    assert "quorum_frame" in blocks and "authored_actions" not in blocks

    invalid = deepcopy(profile["kernels"])
    invalid["protocol"]["moves"][0]["discounts"]["scout"] = 4
    with pytest.raises(ValueError, match=r"kernels\.protocol\.moves\[0\]\.discounts\.scout"):
        systems.save_profile({"id": profile["id"], "kernels": invalid})
    assert systems.profile_for(profile["id"], book=True)["revision"] == profile["revision"]
    with pytest.raises(ValueError, match=r"kernels\.actions: unknown field"):
        kernels.validate({**template, "actions": []})
    with pytest.raises(ValueError, match="Built-in rulesets cannot replace"):
        systems.save_profile({"id": "quorum", "kernels": template})


def test_custom_protocol_plays_on_desk_and_stays_pinned(variant, tmp_path):
    profile, doc = variant
    path = tmp_path / "compact.yaml"
    path.write_text(json.dumps(doc), encoding="utf-8")

    def launch():
        return build_app(str(path), db=str(tmp_path / "table.db"), campaign_id="relay",
                         provider=build_provider("scripted"), seed=0, validate=True, force=True)

    app = launch()
    try:
        state = app.state_payload()
        assert state["system"]["kernel_host"] == "quorum_v1"
        assert state["system"]["id"] == profile["id"]
        assert state["authored"] is None
        assert state["quorum"]["max_drift"] == 2  # Pinned rule beats the legacy scenario field.
        assert state["quorum"]["ledger"][0]["id"] == "relay.status"
        assert app.engine.campaign.runtime["revision"] == profile["revision"]
        assert "kernel_resources" not in app.engine.campaign.entities["pc"].data
        assert "Quorum protocol" in app.session.gm.decision_system
        assert "relay.status: Relay online" in app.session.gm.context_block()

        state = app.turn("I propose the relay is online citing relay.status")
        warrant = state["quorum"]["frame"][0]
        assert warrant["cites"] == ["relay.status"]
        assert state["pc"]["attention"] == 1
        assert app.engine.campaign.entities["pc"].data["quorum_free_propose_used"]
        assert any(e.kind == "warrant" for e in app.engine.campaign.entities.values())

        ok, err, state = app.run_act({"type": "retrieve", "actor": "wing"})
        assert ok, err
        assert state["waiting"] and state["quorum"]["ledger"][-1]["id"] == "relay.status"
        ok, err, state = app.run_act({"type": "continue_roll"})
        assert ok, err
        assert state["quorum"]["ledger"][-1]["id"] == "arrival.vector"
        assert state["last_theater"]["family"] == "quorum"
        assert app.engine.campaign.entities["wing"].data["attention"] == 1
        assert not app.engine.campaign.entities["pc"].data["quorum_free_propose_used"]
    finally:
        app.store.close()

    switched = systems.save_profile({"id": profile["id"], "family": "blank", "sheet": "written",
                                      "kernels": kernels.starter()})
    assert not switched.get("quorum")
    app = launch()
    try:
        assert app.engine.kernel_spec is None
        assert app.engine.runtime_spec == profile["kernels"]
        assert app.state_payload()["system"]["family"] == "quorum"
        ok, err, state = app.run_act({"type": "seal", "actor": "wing"}, player_only=True)
        assert ok, err
        assert set(state["quorum"]["seals"]) == {"pc"}
        ok, err, state = app.run_act({"type": "challenge", "actor": "wing", "warrant": warrant["id"]})
        assert ok, err
        assert len(state["quorum"]["challenges"]) == 1 and not state["quorum"]["locked"]
    finally:
        app.store.close()

    systems.delete_profile(profile["id"])
    app = launch()
    try:
        state = app.state_payload()
        assert state["system"]["quorum"] and state["system"]["rail"]["hands"] == "Pulse"
        for move in [
            {"type": "cite", "warrant": warrant["id"], "cites": ["arrival.vector"]},
            {"type": "pass", "actor": "wing"},
            {"type": "seal"},
            {"type": "pass", "actor": "wing"},
        ]:
            ok, err, state = app.run_act(move)
            assert ok, err
        assert state["status"] == "won"
        assert state["quorum"]["locked"]
        assert set(state["quorum"]["seals"]) == {"pc"}
    finally:
        app.store.close()


def test_pinned_protocol_priority_cost_and_loss(variant):
    _, doc = variant
    scenario = Scenario.from_dict(doc)
    engine = Engine(scenario.build_campaign("limits"))
    session = Session(scenario, engine, manual=True)
    assert session.turn("@propose relay.status Carrier at 19.2 kHz").results[0]["attention"] == 1
    with pytest.raises(EngineError, match=r"needs 2 Attention \(has 1\)"):
        # A failed affordability test can't spend the second seat's action.
        engine.campaign.entities["wing"].data["attention"] = 1
        engine.quorum_move("wing", "retrieve")
    assert engine.quorum_snapshot()["acted_this_pulse"] == ["pc"]
    moves = [{"type": "challenge"}, {"type": "move"}, {"type": "propose"}]
    assert [row["type"] for row in engine.order_quorum_actions(moves)] == ["propose", "move", "challenge"]

    engine.campaign.entities["__quorum__"].data["ticks"] = 3
    result = session.turn("@pass", actor="wing").results[0]
    assert result["failed"] and result["ticks"] == 2 and engine.campaign.status == "lost"

    campaign = scenario.build_campaign("drift")
    campaign.entities["__quorum__"].data["peeked"] = True
    engine = Engine(campaign)
    engine.quorum_move("pc", "pass")
    result = engine.quorum_move("wing", "pass")
    assert result["drift"] == 2 and result["failed"] and "Drift" in result["fail_reason"]

    campaign = scenario.build_campaign("tamper")
    campaign.runtime["spec"]["protocol"]["lose"]["drift_gte"] = 7
    with pytest.raises(ValueError, match="digest"):
        Engine(campaign)


def test_signal_accord_still_needs_all_three_seals():
    scenario = load_scenario(str(Path(__file__).parent / "python_games" / "scenarios" / "signal_accord.yaml"))
    engine = Engine(scenario.build_campaign("signal-accord"))
    assert engine.campaign.runtime["kind"] == "checks"
    assert scenario.build_campaign("legacy", pinned_runtime={"kind": "legacy"}).runtime is None
    before = engine.campaign.entities["composer"].data["attention"]
    engine.quorum_move("composer", "propose", text="Keep the carrier", cites="seed-carrier")
    assert engine.campaign.entities["composer"].data["attention"] == before
    engine.quorum_move("critic", "pass")
    engine.quorum_move("scout", "pass")
    engine.quorum_move("composer", "seal")
    engine.quorum_move("critic", "seal")
    assert not engine.quorum_move("scout", "pass").get("locked")
    engine.quorum_move("composer", "pass")
    engine.quorum_move("critic", "pass")
    assert engine.quorum_move("scout", "seal").get("locked")
