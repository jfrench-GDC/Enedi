import pytest

from dmcore import kernels, systems


def test_starter_resolves_targeted_spend_and_hit_without_mutating_input():
    spec = kernels.validate(kernels.starter())
    state = {actor: kernels.initial_resources(spec) for actor in ("pc", "target")}
    result = kernels.resolve(spec, "strike", "pc", "target", state, lambda sides: 12)
    assert result["hit"] is True
    assert result["balances"] == {
        "pc": {"effort": 1, "guard": 5}, "target": {"effort": 2, "guard": 3},
    }
    assert state["pc"]["effort"] == 2
    result = kernels.resolve(spec, "strike", "pc", "target", state, lambda sides: 4)
    assert result["hit"] is False
    assert result["balances"]["target"] == state["target"]


def test_unaffordable_action_is_refused_before_any_roll():
    spec = kernels.starter()
    state = {actor: kernels.initial_resources(spec) for actor in ("pc", "target")}
    state["pc"]["effort"] = 0
    with pytest.raises(ValueError, match="Not enough resources"):
        kernels.resolve(spec, "strike", "pc", "target", state,
                        lambda sides: pytest.fail("Unauthorized roll"))
    assert state["target"]["guard"] == 5


def test_profile_preserves_kernels_and_rejects_stale_and_invalid_saves(tmp_path, monkeypatch):
    monkeypatch.setattr(systems, "OVERLAY_DIR", tmp_path)
    spec = kernels.starter()
    first = systems.save_profile({"name": "Custom test", "family": "blank",
                                  "engine": True, "kernels": spec})
    key = first["id"]
    assert first["runtime_status"] == "declarative"
    assert first["engine"]
    assert systems.resolve_runtime(key)["spec"] == spec
    second = systems.save_profile({"id": key, "notes": "edited", "revision": first["revision"]})
    assert second["kernels"] == spec
    assert first["revision"] != second["revision"]
    with pytest.raises(ValueError, match="changed on disk"):
        systems.save_profile(first)
    with pytest.raises(ValueError, match="changed on disk"):
        systems.delete_profile(key, expected_revision=first["revision"])
    spec["actions"][0]["hit"]["kind"] = "run_script"
    with pytest.raises(ValueError, match=r"kernels.actions\[0\].hit.kind"):
        systems.save_profile({**second, "kernels": spec})
    assert systems.profile_for(key, book=True) == second


def test_native_engine_cannot_be_replaced_by_overlay(tmp_path, monkeypatch):
    monkeypatch.setattr(systems, "OVERLAY_DIR", tmp_path)
    with pytest.raises(ValueError, match="cannot replace"):
        systems.save_profile({"id": "dicebound", "kernels": kernels.starter()})
    profile = systems.profile_for("dicebound", book=True)
    assert profile["engine"]
    assert profile["runtime_status"] == "builtin"
