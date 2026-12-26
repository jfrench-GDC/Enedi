from copy import deepcopy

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
    assert first["runtime_status"] == "procedures"
    assert first["engine"]
    assert first["kernels"] == spec
    assert systems.resolve_runtime(key)["kind"] == "procedures"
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


@pytest.mark.parametrize(("face", "outcome", "alarm", "resolve"), [
    (1, "setback", 2, 2), (2, "setback", 2, 2), (3, "opening", 1, 2),
    (5, "opening", 1, 2), (6, "clear", 0, 3),
])
def test_roll_outcomes_cover_inclusive_boundaries(face, outcome, alarm, resolve):
    preview = kernels.preview(kernels.card_starter(), "survey", face)
    assert preview["roll"] == face
    assert preview["outcome"]["id"] == outcome
    assert "hit" not in preview
    assert preview["before_tracks"]["player"] == {"resolve": 2, "alarm": 0}
    assert preview["tracks"]["player"] == {"resolve": resolve, "alarm": alarm}


@pytest.mark.parametrize(("action", "opposing_hand", "outcome", "track", "value"), [
    ("interpret", ["tangled_mark"], "win", "resolve", 1),
    ("unravel", ["tangled_mark"], "loss", "alarm", 1),
    ("interpret", ["lantern_notes"], "tie", "resolve", 2),
])
def test_opposed_card_plays_spend_once_without_a_roll(action, opposing_hand, outcome, track, value):
    spec = kernels.card_starter()
    spec["card_struggle"]["opposition_hand"] = opposing_hand
    result = kernels.preview(spec, action, face="not used")
    assert result["roll"] is None
    assert result["outcome"]["id"] == outcome
    assert result["balances"]["player"]["effort"] == 1
    assert result["before_hands"]["player"] == ["lantern_notes"]
    assert result["hands"] == {"player": [], "sample_target": opposing_hand}
    assert result["tracks"]["sample_target"][track] == value


@pytest.mark.parametrize(("path", "replacement", "error"), [
    (("tracks", 0, "kind"), "number", r"tracks\[0\].kind"),
    (("actions", 2, "roll", "outcomes", 1, "min"), 2, "ranges overlap"),
    (("actions", 2, "roll", "outcomes", 1, "min"), 4, "each die face"),
    (("actions", 2, "roll", "threshold"), 5, "threshold: unknown field"),
    (("actions", 2, "hit"), {"kind": "none"}, "hit: unknown field"),
    (("actions", 2, "roll", "outcomes", 0, "effect", "track"), "effort", "effect.track"),
    (("card_struggle", "icons"), ["scroll", "made_up"], r"icons\[1\]"),
    (("card_struggle", "cards", 0, "icons"), {"skull": 1}, "icons.skull"),
    (("card_struggle", "cards", 0, "plays", 0, "id"), "strike", "duplicate action"),
    (("card_struggle", "cards", 0, "plays", 0, "icon"), "skull", "plays.*icon"),
    (("card_struggle", "cards", 0, "plays", 0, "icon_cost"), 3, "icon_cost"),
    (("card_struggle", "cards", 0, "plays", 0, "win"), {"kind": "reveal_clue"}, "win.kind"),
    (("card_struggle", "hand"), ["hidden_card"], r"hand\[0\]"),
    (("card_struggle", "hand"), ["lantern_notes", "lantern_notes"], "duplicate identifier"),
])
def test_expanded_kernel_rejects_bad_vocabulary_and_ambiguous_math(path, replacement, error):
    spec = kernels.card_starter()
    parent = spec
    for key in path[:-1]:
        parent = parent[key]
    parent[path[-1]] = replacement
    with pytest.raises(ValueError, match=error):
        kernels.validate(spec)


def test_preview_is_detached_and_card_cost_refusal_does_not_roll():
    spec = kernels.card_starter()
    first = kernels.preview(spec, "interpret")
    first["before_hands"]["player"].clear()
    assert kernels.preview(spec, "interpret")["before_hands"]["player"] == ["lantern_notes"]
    snapshot = deepcopy(spec)
    with pytest.raises(ValueError, match="Not enough resources"):
        kernels.resolve(
            spec, "unravel", "player", "sample_target",
            {**first["before"], "player": {"effort": 0, "guard": 5}},
            lambda sides: pytest.fail("A struggle never rolls"),
            tracks=first["before_tracks"],
            hands={"player": ["lantern_notes"], "sample_target": ["tangled_mark"]},
        )
    assert spec == snapshot


def test_card_only_spec_can_run_without_resource_pools_or_rolls():
    spec = kernels.card_starter()
    spec["resources"] = []
    spec["actions"] = []
    for play in spec["card_struggle"]["cards"][0]["plays"]:
        play["cost"] = {}
    spec["tracks"][0]["initial"] = 0
    result = kernels.preview(spec, "interpret")
    assert result["balances"] == {"player": {}, "sample_target": {}}
    assert result["outcome"]["id"] == "win"
    assert result["tracks"]["sample_target"]["resolve"] == 0
