"""Games that Stats plays by itself, on the Rust host without Python, beside the Python ones."""

from __future__ import annotations

import json

import enedi_core
import pytest

from dmcore.playtest_stats import feature_manifest, replay_playthrough
from dmcore.scenario import load_scenario
from dmcore.state import StateStore
from dmcore.synthetic_play import run_automated_playtests

from .test_catalogue_live_table import GAMES, SCENARIOS, _scenario
from .test_catalogue_play_parity import _differences, _event_less, _held, _in_order, _plain, _save

GAMES_WITH_SCENES = ["ember_hollow", "the_haunting", "nightmare_dicebound", "vampire_smoke", "year_zero_smoke",
                     "lattice_handshake", "army-of-the-damned", "signal_accord", "fixtures/relay_compact"]


def _ask(database, *command: str) -> dict:
    return json.loads(enedi_core.stats_query(str(database), str(SCENARIOS), list(command)))


def _kept(database, run: dict) -> dict:
    """The saved game and its log. The Python rows repeat every earlier roll."""
    store = StateStore(str(database))
    try:
        campaign = store.load_campaign(run["campaign_id"]).to_dict()
        rows = store.load_action_log(run["campaign_id"])
    finally:
        store.close()
    before = 0
    for row in rows:
        rolls = row["state"]["rolls"]
        row["state"].pop("rolls_before", None)
        if len(rolls) >= before and database.name.startswith("python"):
            row["state"]["rolls"], before = rolls[before:], len(rolls)
        row.pop("seq")
    campaign, rows = json.loads(json.dumps([campaign, rows]).replace(run["campaign_id"], "camp"))
    saved = _held(_save(campaign))
    # They are read back by id, and a note taken in play gets a new one.
    saved["facts"].sort(key=lambda fact: (fact["kind"], fact["text"]))
    if not saved["roll_log"]:
        saved["roller_state"] = None
    return _event_less(_plain({"campaign": saved, "log": _in_order(rows, campaign)}))


@pytest.mark.parametrize("name", [*GAMES_WITH_SCENES, *GAMES])
def test_stats_plays_the_same_games_without_python(name, tmp_path, monkeypatch):
    path = _scenario(name, tmp_path)
    ours, theirs = tmp_path / "rust.sqlite", tmp_path / "python.sqlite"
    scenario = load_scenario(str(path))
    store = StateStore(str(theirs))
    expected = run_automated_playtests(
        scenario, store, n_det=2, n_live=0, step_cap=40, use_llm=False,
        manifest=feature_manifest(scenario.raw, scenario.ruleset))
    store.close()
    monkeypatch.setenv("DM_PYTHON", "/no/python/here")
    monkeypatch.setenv("DM_CONTENT", str(SCENARIOS.parent))
    played = _ask(ours, "--cmd", "batch", "--scenario", str(path), "--n-det", "2", "--n-live", "0", "--step-cap", "40")
    assert played["count"] == 2 and played["runs"][0]["steps"] > 1
    for mine, other in zip(played["runs"], expected["runs"]):
        unlike = _differences({**mine, "campaign_id": ""}, {**other, "campaign_id": ""})
        unlike += _differences(_kept(ours, mine), _kept(theirs, other))
        assert not unlike, unlike[:8]
        again = _ask(ours, "--cmd", "replay", "--scenario-id", scenario.id, "--campaign", mine["campaign_id"])
        assert again["ok"], again
        store = StateStore(str(theirs))
        assert replay_playthrough(store, other["campaign_id"])["ok"]
        store.close()
    # A game whose dice are thrown anew each time is a different one here.
    thrown = tmp_path / "thrown.sqlite"
    (free,) = _ask(thrown, "--cmd", "batch", "--scenario", str(path), "--n-det", "0", "--n-live", "1",
                   "--step-cap", "40")["runs"]
    last = _ask(thrown, "--cmd", "replay", "--scenario-id", scenario.id, "--campaign", free["campaign_id"])
    assert last["reason"] == "non_deterministic"
