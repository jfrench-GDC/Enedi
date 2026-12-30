"""Platform P3: quorum_v1 protocol config variant without forking quorum.py."""
from __future__ import annotations

from pathlib import Path

import pytest

from dmcore import kernels
from dmcore.engine import Engine, EngineError
from dmcore.engines import quorum
from dmcore.scenario import load_scenario
from dmcore.session import Session


ROOT = Path(__file__).resolve().parents[1]
BASELINE = ROOT / "tests" / "python_games" / "scenarios" / "fixtures" / "quorum_minimal.yaml"
VARIANT = ROOT / "tests" / "python_games" / "scenarios" / "fixtures" / "relay_compact.yaml"
SIGNAL = ROOT / "tests" / "python_games" / "scenarios" / "signal_accord.yaml"


def test_variant_is_config_only_same_native_module():
    baseline = load_scenario(str(BASELINE))
    variant = load_scenario(str(VARIANT))
    assert baseline.ruleset == "quorum"
    assert variant.ruleset == "relay-compact"

    base_engine = Engine(baseline.build_campaign("q-min"))
    var_engine = Engine(variant.build_campaign("relay"))
    assert base_engine.campaign.runtime["kind"] == "checks"
    assert baseline.build_campaign("legacy", pinned_runtime={"kind": "legacy"}).runtime is None
    assert var_engine.runtime_host == kernels.PROTOCOL_HOST
    assert var_engine.kernel_spec is None

    base_proto = base_engine._quorum_protocol
    var_proto = var_engine._quorum_protocol
    assert base_proto is quorum.DEFAULT_PROTOCOL
    assert var_proto is not None
    assert var_proto is not quorum.DEFAULT_PROTOCOL
    # Same move ids / handlers; different Attention costs and win/lose knobs.
    assert {name for name, _ in var_proto.moves} == set(quorum.MOVES)
    propose = dict(var_proto.moves)["propose"]
    retrieve = dict(var_proto.moves)["retrieve"]
    assert propose.attention == 3
    assert retrieve.attention == 2
    assert var_proto.min_seals == 1
    assert var_proto.max_open_challenges == 0
    assert var_proto.ticks_lte == 2
    assert var_proto.drift_gte == 2
    assert base_proto.min_seals == "all"
    assert dict(base_proto.moves)["propose"].attention == 1
    assert dict(base_proto.moves)["retrieve"].attention == 1


def test_baseline_quorum_minimal_and_signal_accord_still_pass():
    scenario = load_scenario(str(BASELINE))
    engine = Engine(scenario.build_campaign("q-min-play"))
    session = Session(scenario, engine, manual=True)
    session.turn("@propose seed-carrier Carrier locked", actor="pc")
    # Single-seat table: Seal on the next pulse locks under default min_seals=all.
    result = engine.quorum_move("pc", "seal")
    assert result.get("locked")
    assert engine.campaign.status == "won"

    signal = load_scenario(str(SIGNAL))
    engine = Engine(signal.build_campaign("signal-parity"))
    assert engine.campaign.runtime["kind"] == "checks"
    assert signal.build_campaign("legacy", pinned_runtime={"kind": "legacy"}).runtime is None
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


def test_variant_exercises_different_costs_and_single_seal_win():
    scenario = load_scenario(str(VARIANT))
    issues = [i for i in scenario.validate() if not str(i).startswith("warning:")]
    assert issues == []
    engine = Engine(scenario.build_campaign("relay-play"))
    session = Session(scenario, engine, manual=True)

    # Scout free-propose once (role discount / free propose path); Attention stays usable.
    assert session.turn("@propose relay.status Carrier at 19.2 kHz").results[0]["attention"] == 1
    with pytest.raises(EngineError, match=r"needs 2 Attention"):
        engine.campaign.entities["wing"].data["attention"] = 1
        engine.quorum_move("wing", "retrieve")

    # One Seal wins when max_open_challenges is 0 and min_seals is 1.
    # Win is evaluated on pulse close (every seat acted), not mid-pulse.
    campaign = scenario.build_campaign("relay-seal")
    engine = Engine(campaign)
    session = Session(scenario, engine, manual=True)
    session.turn("@propose relay.status Carrier at 19.2 kHz", actor="pc")
    engine.quorum_move("wing", "pass")  # close propose pulse
    engine.quorum_move("pc", "seal")
    result = engine.quorum_move("wing", "pass")  # close seal pulse → lock
    assert result.get("locked")
    assert campaign.status == "won"
    assert set(engine.quorum_snapshot()["seals"]) == {"pc"}
