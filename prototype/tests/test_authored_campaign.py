import json
import sqlite3
from contextlib import closing
from copy import deepcopy

import pytest

from dmcore import kernels, systems
from dmcore.author import check_document, read_document, save_document
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.scenario import Scenario
from dmcore.provider import build_provider
from dmcore.serve import App, build_app
from dmcore.session import Session, execute_action
from dmcore.state import StateStore


@pytest.fixture
def authored(tmp_path, monkeypatch):
    overlay = tmp_path / "overlays"
    monkeypatch.setattr(systems, "OVERLAY_DIR", overlay)
    profile = systems.save_profile({"name": "Trial Rules", "family": "blank",
                                    "kernels": kernels.starter()})
    doc = {
        "id": "trial",
        "ruleset": profile["id"],
        "starting_location": "room",
        "locations": [{"id": "room", "exits": ["hall"]}, {"id": "hall"}],
        "party": [{"id": "pc", "name": "Player"}, {"id": "ally", "name": "Ally"}],
        "npcs": [
            {"id": "guide", "location": "room"},
            {"id": "down", "location": "room", "hp": 0},
            {"id": "hidden", "location": "room", "hidden": True},
            {"id": "remote", "location": "hall"},
            {"id": "unplaced"},
        ],
        "items": [{"id": "lantern", "location": "room"}],
        "encounters": [{"id": "trial", "location": "room", "enemies": [
            {"id": "foe", "name": "Foe", "hp": 3, "ac": 10, "damage": "1d4"},
        ]}],
    }
    return profile, doc, tmp_path / "world.db"


def dispatch(engine, action, actor="pc", target=None, **extra):
    return execute_action({"type": "kernel_action", "actor": actor, "action": action,
                           "target": target, **extra}, engine)


def test_host_uses_pinned_actions_after_restart_and_binds_the_actor(authored, tmp_path):
    profile, doc, db = authored
    path = tmp_path / "hosted.yaml"
    path.write_text(json.dumps(doc), encoding="utf-8")
    provider = build_provider("scripted")
    app = build_app(str(path), db=str(db), campaign_id="hosted", provider=provider,
                    seed=0, validate=True, force=True)
    try:
        ok, err, state = app.commit_action(
            App.run_act, {"type": "kernel_action", "action": "strike", "actor": "ally", "target": "foe"},
            player_only=True,
        )
        assert ok, err
        assert state["authored"]["resources"][0]["current"] == 1
        assert app.engine.campaign.entities["ally"].data["kernel_resources"]["effort"] == 2
        assert "balances" not in app.transcript[-1]["meta"]
    finally:
        app.store.close()
    systems.delete_profile(profile["id"])
    resumed = build_app(str(path), db=str(db), campaign_id="hosted", provider=provider,
                        seed=0, validate=True, force=True)
    try:
        assert resumed.state_payload()["authored"]["resources"][0]["current"] == 1
    finally:
        resumed.store.close()


def test_authoring_and_launch_require_an_executable_profile(authored, tmp_path):
    profile, doc, _ = authored
    assert check_document(doc)["ok"]
    path = tmp_path / "trial.yaml"
    path.write_text(json.dumps({**doc, "ruleset": "ember-lite"}), encoding="utf-8")
    assert save_document(str(path), {"ruleset": profile["id"]})["ok"]
    campaign = Scenario.from_dict(read_document(str(path))).build_campaign("trial")
    assert campaign.runtime["revision"] == profile["revision"]
    assert campaign.runtime["spec"] == profile["kernels"]
    assert len(campaign.runtime["digest"]) == 64
    assert campaign.entities["pc"].data["kernel_resources"] == {"effort": 2, "guard": 5}
    assert "kernel_resources" not in campaign.entities["lantern"].data
    assert campaign.entities["guide"].data["kernel_resources"] == {"effort": 2, "guard": 5}
    with pytest.raises(ValueError, match="starting_location"):
        Scenario.from_dict({**doc, "starting_location": ""}).build_campaign("trial")

    book = systems.save_profile({"name": "Written Only", "family": "blank"})
    overlay = systems.OVERLAY_DIR / f"{book['id']}.json"
    invalid_spec = kernels.starter()
    invalid_spec["actions"][0]["hit"]["kind"] = "run_script"
    broken = json.loads(overlay.read_text(encoding="utf-8"))
    (systems.OVERLAY_DIR / "invalid-rules.json").write_text(
        json.dumps({**broken, "id": "invalid-rules", "kernels": invalid_spec}), encoding="utf-8",
    )
    for key in (book["id"], "unknown-rules", "invalid-rules"):
        invalid = {**doc, "ruleset": key}
        assert not check_document(invalid)["ok"]
        assert not save_document(str(path), {"ruleset": key})["ok"]
        assert read_document(str(path))["ruleset"] == profile["id"]
        with pytest.raises(ValueError, match="not supported for play"):
            Scenario.from_dict(invalid).build_campaign("trial")


def test_pinned_runtime_and_action_logs_survive_overlay_edits_and_deletion(authored):
    profile, doc, path = authored
    scenario = Scenario.from_dict(doc)
    with StateStore(str(path)) as store:
        engine = Engine(scenario.build_campaign("trial"), store, roller=Roller(seed=0))
        result = dispatch(engine, "strike", target="foe", roll=1, cost={})
        assert result["roll"] == 13 and result["hit"] is True
        assert result["balances"] == {
            "pc": {"effort": 1, "guard": 5}, "foe": {"effort": 2, "guard": 3},
        }
        assert engine.campaign.entities["foe"].hp == 3
        pinned = engine.campaign.state_signature()
        assert engine.campaign.event_log[-1].payload["roll"] == 13
        assert engine.campaign.roll_log[-1].outcome == "hit"

    spec = kernels.starter()
    spec["actions"][1]["hit"]["amount"] = -5
    systems.save_profile({"id": profile["id"], "revision": profile["revision"], "kernels": spec})
    fresh = scenario.build_campaign("new")
    assert fresh.runtime["digest"] != pinned["runtime"]["digest"]
    assert fresh.runtime["spec"]["actions"][1]["hit"]["amount"] == -5
    systems.delete_profile(profile["id"])

    with StateStore(str(path)) as store:
        saved = store.load_campaign("trial")
        assert saved.state_signature() == pinned
        assert any("not supported" in issue for issue in scenario.validate())
        assert not [issue for issue in scenario.validate(campaign=saved)
                    if not issue.startswith("warning:")]
        engine = Engine(saved, store, roller=Roller(seed=0))
        assert dispatch(engine, "strike", target="foe")["balances"]["foe"]["guard"] == 1
        assert dispatch(engine, "refresh")["balances"]["pc"]["effort"] == 3
        assert len(saved.roll_log) == 2  # deterministic refresh does not roll
        assert len(saved.event_log) == 3


def test_rejections_do_not_spend_roll_write_or_publish_results(authored):
    _, doc, path = authored
    with StateStore(str(path)) as store:
        campaign = Scenario.from_dict(doc).build_campaign("trial")
        engine = Engine(campaign, store, roller=Roller(seed=2))
        campaign.entities["pc"].data["kernel_resources"]["effort"] = 0
        store.save(campaign)
        before = campaign.to_dict()
        assert {t["id"] for t in engine.kernel_targets("pc")} == {"ally", "guide", "foe"}
        assert engine.kernel_targets("guide") == []
        for action, actor, target, reason in [
            ("unknown", "pc", None, "Unknown action"),
            ("strike", "guide", "ally", "Actor is not available"),
            ("strike", "pc", "pc", "Choose another actor"),
            ("strike", "pc", "remote", "Target is not available"),
            ("strike", "pc", "down", "Target is not available"),
            ("strike", "pc", "hidden", "Target is not available"),
            ("strike", "pc", "unplaced", "Target is not available"),
            ("strike", "pc", "lantern", "Target is not available"),
            ("strike", "pc", [], "Target is not available"),
            ("refresh", "pc", "foe", "targets yourself"),
            ("strike", "pc", "foe", "Not enough resources"),
        ]:
            with pytest.raises(EngineError, match=reason):
                dispatch(engine, action, actor, target)
            assert campaign.to_dict() == before
            assert store.load_campaign("trial").state_signature() == campaign.state_signature()
            assert engine.roller.history == []
            assert engine.last_result is None

        assert Session(Scenario.from_dict(doc), engine, manual=True).turn(
            "@kernel_action refresh", actor="ally"
        ).results[0]["actor"] == "ally"
        miss = dispatch(engine, "strike", actor="ally", target="foe")
        assert miss["roll"] == 2 and miss["hit"] is False
        assert miss["balances"]["ally"]["effort"] == 2
        assert miss["balances"]["foe"]["guard"] == 5


def test_missing_or_changed_snapshot_fails_closed(authored):
    _, doc, path = authored
    campaign = Scenario.from_dict(doc).build_campaign("trial")
    original = deepcopy(campaign.runtime)
    with StateStore(str(path)) as store:
        store.create_campaign(campaign)
        campaign.runtime["spec"]["actions"][0]["hit"]["amount"] = 0
        with pytest.raises(ValueError, match="digest"):
            Engine(campaign)
        with pytest.raises(ValueError, match="pinned runtime cannot change"):
            store.save(campaign)
        assert store.load_campaign("trial").runtime == original
        campaign.runtime = None
        with pytest.raises(ValueError, match="no pinned runtime"):
            Engine(campaign)


def test_failed_persistence_rolls_back_action(authored):
    _, doc, path = authored
    with StateStore(str(path)) as store:
        campaign = Scenario.from_dict(doc).build_campaign("trial")
        engine = Engine(campaign, store, roller=Roller(seed=0))
        store.save(campaign)
        before = campaign.to_dict()
        store.conn.execute("""
            CREATE TRIGGER reject_event BEFORE INSERT ON event_log
            BEGIN SELECT RAISE(ABORT, 'test write failure'); END
        """)
        with pytest.raises(sqlite3.IntegrityError, match="test write failure"):
            dispatch(engine, "strike", target="foe")
        assert campaign.to_dict() == before
        assert store.load_campaign("trial").state_signature() == campaign.state_signature()
        assert engine.last_result is None


def test_legacy_builtin_save_migrates_without_an_authored_runtime(tmp_path):
    path = str(tmp_path / "legacy.db")
    with closing(sqlite3.connect(path)) as old:
        old.executescript("""
            CREATE TABLE campaigns (
                id TEXT PRIMARY KEY, scenario_id TEXT NOT NULL, ruleset TEXT NOT NULL,
                status TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
                current_location TEXT, objectives TEXT NOT NULL
            );
            INSERT INTO campaigns VALUES ('legacy','s','ember-lite','active','then','then',NULL,'{}');
        """)
    with StateStore(path) as store:
        campaign = store.load_campaign("legacy")
        engine = Engine(campaign, store)
        assert campaign.runtime is None and engine.kernel_spec is None
        with pytest.raises(EngineError, match="no authored actions"):
            dispatch(engine, "refresh")
        assert engine.roll("1d6").total in range(1, 7)
        assert store.load_campaign("legacy").runtime is None
