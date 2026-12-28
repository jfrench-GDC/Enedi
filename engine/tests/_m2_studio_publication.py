"""Installed-runtime half of the headless Studio publication test."""

from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

from dmcore import core_bridge, systems
from dmcore.contract import compile_profile
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore


def prove_blank_studio_book(draft):
    """M2.0: run the very Book sent by Studio, not a separately authored substitute."""
    from build_catalog import save_studio_book

    with TemporaryDirectory() as directory:
        root = Path(directory)
        overlays = root / "rulesets"
        overlays.mkdir()
        with patch.object(systems, "OVERLAY_DIR", overlays), core_bridge.python_gameplay_disabled():
            assert not draft.get("built_in")
            saved = save_studio_book(draft, {})
            profile = systems.profile_for(saved["id"], book=True)
            assert profile["family"] == "blank"
            assert profile["runtime_status"] == "procedures"
            assert profile.get("characters"), "saved book must keep authored characters"
            compiled = compile_profile(profile)
            assert compiled["ok"], compiled["diagnostics"]
            document = compiled["plan"]["document"]
            linked, = profile["procedures"]["presents"]["studio_book"]
            action = next(row for row in document["procedures"] if row["id"] == linked)
            sounding = next(row for row in document["resources"] if row["label"] == "Sounding")
            assert action["cost"] == [{"resource": sounding["id"], "amount": 1}]
            assert sounding["sheet"]["field"] == "tide"
            assert sounding["visibility"] == "owner"
            characters = {row["id"]: row for row in profile["characters"]}
            mara = characters["mara"]
            assert mara["tide"] == 1
            party = [
                {"id": mara["id"], "name": "Mara", "fields": {"tide": mara["tide"]}},
                {"id": "bo", "name": "Bo", "fields": {"tide": 0}},
            ]

            def projected(engine, seat):
                view = panel(engine, engine.campaign.entities[seat])
                offer = next(row for row in view["actions"] if row["id"] == action["id"])
                balance = next(row["current"] for row in view["resources"]
                               if row["id"] == sounding["id"])
                return view, (not offer["blocked"], balance)

            outcomes = []
            for seed, expected_hit in ((1, False), (9, True)):
                key = f"tide-play-{seed}"
                scene = {"id": key, "title": "The sounding", "ruleset": profile["id"],
                         "starting_location": "quay", "locations": [{"id": "quay", "name": "Quay"}],
                         "party": party}
                path = str(root / f"{key}.sqlite")
                with StateStore(path, enable_mirror=False) as store:
                    campaign = Scenario.from_dict(scene).build_campaign(key, seed=seed)
                    for member in party:
                        assert campaign.entities[member["id"]].data.get("fields") == member["fields"]
                    campaign.seed = seed
                    campaign.deterministic = True
                    campaign.play_source = "human"
                    campaign.scenario_revision = store.upsert_scenario_version(key, scene, source="play")
                    store.create_campaign(campaign)
                    engine = Engine(campaign, store=store, roller=Roller(seed=seed))
                    assert projected(engine, "mara")[1] == (True, 1)
                    other_before, other_state = projected(engine, "bo")
                    assert other_state == (False, 0)
                    other_before = deepcopy(other_before)
                    play = {"type": "kernel_action", "actor": "mara",
                            "action": action["id"], "command_id": "sound"}
                    before = deepcopy(store.load_campaign(key).procedure_state)
                    with TestCase().assertRaises(EngineError):
                        execute_action(dict(play, actor="bo", command_id="unaffordable"), engine)
                    assert store.load_campaign(key).procedure_state == before
                    assert engine.roller.history == []

                    receipt = execute_action(play, engine)
                    assert receipt["hit"] is expected_hit, receipt
                    assert projected(engine, "mara")[1] == (False, 0)
                    assert projected(engine, "bo")[0] == other_before
                    pin = deepcopy(engine.campaign.runtime)
                    assert engine.campaign.procedure_state["executor"] == core_bridge.RUST
                    assert pin["kind"] == "procedures" and pin["digest"]

                with StateStore(path, enable_mirror=False) as store:
                    engine = Engine(store.load_campaign(key), store=store)
                    assert engine.campaign.runtime == pin
                    assert projected(engine, "mara")[1] == (False, 0)
                    assert projected(engine, "bo")[0] == other_before
                    duplicate = execute_action(play, engine)
                    assert duplicate == dict(receipt, duplicate=True)
                    assert len(store.load_campaign(key).roll_log) == 1
                    replay = replay_playthrough(store, key)
                    assert replay["ok"], replay
                outcomes.append({"hit": receipt["hit"], "roll": receipt["roll"]})
            return {"action": action["id"], "outcomes": outcomes}
