import http.cookiejar
import json
import sqlite3
import threading
from contextlib import closing
from copy import deepcopy
from urllib.error import HTTPError
from urllib.request import HTTPCookieProcessor, Request, build_opener

import pytest

from dmcore import kernels, systems
from dmcore.author import check_document, read_document, save_document
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.scenario import Scenario
from dmcore.provider import build_provider
from dmcore.serve import App, build_app, make_server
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
        if state.get("waiting") == "Waiting for the roll":
            ok, err, state = app.commit_action(
                App.run_act, {"type": "continue_roll"}, player_only=True,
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
        store.install_abort_trigger("event_log")
        with pytest.raises(sqlite3.IntegrityError, match="test write failure"):
            dispatch(engine, "strike", target="foe")
        paused = store.load_campaign("trial")
        assert paused.entities["pc"].data == before["entities"]["pc"]["data"]
        assert paused.entities["foe"].data == before["entities"]["foe"]["data"]
        assert not paused.roll_log
        assert (paused.procedure_state or {}).get("pending", {}).get("kind") == "waiting_roll"
        assert paused.state_signature() == campaign.state_signature()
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


def test_expanded_host_routes_preview_and_authenticated_card_actions(authored, tmp_path):
    _, doc, db = authored
    spec = kernels.card_starter()
    profile = systems.save_profile({"name": "Lantern Rules", "family": "blank", "kernels": spec})
    path = tmp_path / "cards.yaml"
    path.write_text(json.dumps({**doc, "ruleset": profile["id"]}), encoding="utf-8")
    provider = build_provider("scripted")
    app = build_app(str(path), db=str(db), campaign_id="cards", provider=provider,
                    seed=0, validate=True, force=True, token="host-card", guest_token="guest-card")
    with make_server(app, "127.0.0.1", 0) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        base = f"http://127.0.0.1:{server.server_port}"
        host = build_opener(HTTPCookieProcessor(http.cookiejar.CookieJar()))
        guest = build_opener(HTTPCookieProcessor(http.cookiejar.CookieJar()))

        def post(client, route, data):
            req = Request(base + route, data=json.dumps(data).encode(),
                          headers={"Content-Type": "application/json"})
            try:
                with client.open(req) as response:
                    return response.status, json.load(response)
            except HTTPError as exc:
                return exc.code, json.load(exc)

        try:
            with host.open(base + "/gm?k=host-card"), guest.open(base + "/join?k=guest-card"):
                pass
            before = app.engine.campaign.to_dict()
            payload = {"kernels": spec, "action": "interpret"}
            assert post(guest, "/api/ruleset/preview", payload)[0] == 403
            code, preview = post(host, "/api/ruleset/preview", payload)
            assert code == 200 and preview["result"]["outcome"]["id"] == "win"
            assert app.engine.campaign.to_dict() == before
            request = {"type": "kernel_action", "action": "interpret", "target": "foe",
                       "actor": "ally", "cost": {}, "hand": ["lantern_notes"], "strength": 0}
            assert post(guest, "/api/act", request)[0] == 403
            assert post(guest, "/api/seats/claim", {"seat": "pc"})[0] == 200
            with guest.open(base + "/api/state") as response:
                panel = json.load(response)["authored"]
            assert panel["icons"] == ["scroll", "tentacle"]
            assert panel["hand"] == [{"id": "lantern_notes", "label": "Lantern Notes",
                                      "icons": {"scroll": 2, "tentacle": 1},
                                      "plays": ["interpret", "unravel"]}]
            assert [row["kind"] for row in panel["tracks"]] == ["track", "clock"]
            assert [row["id"] for row in panel["actions"][2]["roll"]["outcomes"]] == [
                "setback", "opening", "clear",
            ]

            code, state = post(guest, "/api/act", request)
            if code == 200 and state.get("waiting") == "Waiting for the roll":
                code, state = post(guest, "/api/act", {"type": "continue_roll"})
            assert code == 200 and state["authored"]["hand"] == []
            assert state["authored"]["resources"][0]["current"] == 1
            assert state["authored"]["actions"][-1]["blocked"] == "Card is not in hand"
            meta = app.transcript[-1]["meta"]
            assert meta["actor"] == "pc"
            assert meta["struggle"] == preview["result"]["struggle"]
            assert not ({"balances", "hands", "tracks"} & meta.keys())
            ally = app.engine.campaign.entities["ally"]
            target = app.engine.campaign.entities["foe"]
            assert ally.data["kernel_resources"]["effort"] == 2
            assert ally.data["kernel_hand"] == ["lantern_notes"]
            assert target.data["kernel_hand"] == ["tangled_mark"]
            assert target.data["kernel_tracks"]["resolve"] == 1
            assert app.engine.campaign.roll_log == []

            before = app.engine.campaign.to_dict()
            code, refusal = post(guest, "/api/act", request)
            assert code == 400 and refusal["error"] == "Card is not in hand"
            assert app.engine.campaign.to_dict() == before
            for _ in range(8):
                code, state = post(guest, "/api/act", {"type": "kernel_action", "action": "survey"})
                if code == 200 and state.get("waiting") == "Waiting for the roll":
                    code, state = post(guest, "/api/act", {"type": "continue_roll"})
                assert code == 200
            assert state["authored"]["tracks"][1]["current"] == 4
            assert state["authored"]["tracks"][1]["filled"] is True
            assert {row.outcome for row in app.engine.campaign.roll_log} <= {"setback", "opening", "clear"}
            assert len(app.engine.campaign.roll_log) == 8
        finally:
            server.shutdown()
            thread.join()
            app.store.close()

    systems.delete_profile(profile["id"])
    with StateStore(str(db)) as store:
        resumed = Engine(store.load_campaign("cards"), store)
        assert resumed.campaign.entities["pc"].data["kernel_hand"] == []
        assert resumed.campaign.entities["pc"].data["kernel_tracks"]["alarm"] == 4
        assert resumed.campaign.entities["foe"].data["kernel_tracks"]["resolve"] == 1
        assert resumed.campaign.event_log[0].payload["outcome"]["id"] == "win"
        with pytest.raises(EngineError, match="Card is not in hand"):
            dispatch(resumed, "interpret", target="foe")


def test_card_refusals_and_failed_writes_leave_typed_state_unchanged(authored):
    profile, doc, path = authored
    spec = kernels.card_starter()
    systems.save_profile({"id": profile["id"], "revision": profile["revision"], "kernels": spec})
    with StateStore(str(path)) as store:
        campaign = Scenario.from_dict(doc).build_campaign("trial")
        engine = Engine(campaign, store, roller=Roller(seed=0))
        pc = campaign.entities["pc"]
        pc.data["kernel_resources"]["effort"] = 0
        store.save(campaign)
        before = campaign.to_dict()
        with pytest.raises(EngineError, match="Not enough resources"):
            dispatch(engine, "interpret", target="foe")
        with pytest.raises(EngineError, match="Target is not available"):
            dispatch(engine, "interpret", target="hidden")
        assert campaign.to_dict() == before

        pc.data["kernel_resources"]["effort"] = 1
        store.save(campaign)
        before = campaign.to_dict()
        store.install_abort_trigger("event_log")
        with pytest.raises(sqlite3.IntegrityError, match="test write failure"):
            dispatch(engine, "interpret", target="foe")
        assert campaign.to_dict() == before
        assert store.load_campaign("trial").state_signature() == campaign.state_signature()
        assert engine.roller.history == []
        assert engine.last_result is None
