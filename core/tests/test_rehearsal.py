"""Compare saved v1 checks with the typed Rust rehearsal, then mutate the draft."""
import json
from copy import deepcopy
from pathlib import Path

import pytest

from dmcore.core_bridge import compile_authoring, import_checks, rehearse_authoring
from dmcore.procedures import ProcedureError, run

HERE = Path(__file__).parent
PROFILE = HERE.parents[1] / "engine/rulesets/ash-ledger.json"


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def test_real_profile_preserved_and_twenty_faces_match_then_change_only_the_boundary():
    profile = load(PROFILE)
    imported = import_checks(profile)
    assert imported["scope"] == "procedures_only"
    assert imported["original"] == load(PROFILE) == profile
    assert {"book", "kit", "world"} <= set(imported["outside_scope"])
    assert imported["source_paths"]["actor.value.check-1"] == "/procedures/procedures/0/steps/0/against/lit"
    draft = imported["draft"]
    case = load(HERE / "bell-case.json")
    commands = [dict(case["commands"][0], positions=[n]) for n in range(1, 21)]
    case["commands"] = commands
    first = rehearse_authoring(draft, case)
    assert first["plan_digest"] == compile_authoring(draft)["digest"]
    for pos, receipt in enumerate(first["receipts"], 1):
        legacy = run(profile["procedures"], "check-1", {"actor": "ada"}, force={"roll": [pos]})
        result = receipt["trace"][-1]
        assert receipt["accepted"]
        assert receipt["outputs"] == result["outputs"] == legacy["outputs"]
        assert receipt["captures"]["roll"]["faces"] == legacy["captures"]["roll"]["faces"]
        assert receipt["captures"]["roll"]["readings"]["margin"] == result["margin"]
        assert result["value"] == legacy["captures"]["roll"]["faces"][0]
        assert result["margin"] == legacy["captures"]["roll"]["readings"]["margin"]
    draft["rules"]["values"][0]["initial"]["number"] = 14
    second = rehearse_authoring(draft, case)
    assert second["plan_digest"] != first["plan_digest"]
    pairs = zip(first["receipts"], second["receipts"], strict=True)
    assert [n for n, (a, b) in enumerate(pairs, 1)
            if a["outputs"] != b["outputs"]] == [14]
    assert imported["original"] == load(PROFILE)


def test_no_silent_conversion_of_native_or_unsupported_rules():
    profile = load(PROFILE)
    for patch in ({"family": "dicebound"}, {"built_in": True}, {"sheet": "pool"}):
        with pytest.raises(ProcedureError):
            import_checks({**profile, **patch})
    row = deepcopy(profile["procedures"]["procedures"][0])
    row["steps"][0]["explode"] = True
    profile["procedures"]["procedures"].append(row)
    with pytest.raises(ProcedureError, match="/procedures/procedures/1/steps/0/explode"):
        import_checks(profile)


def test_ability_edit_changes_cost_and_refusal_is_atomic():
    draft = load(HERE / "harbour.json")
    case = load(HERE / "harbour-case.json")
    initial, expired = rehearse_authoring(draft, case)["receipts"]
    assert initial["accepted"]
    assert initial["state"]["balances"] == {"ada.resource.oil": 0, "ada.track.light": 4}
    assert initial["state"]["locations"]["ada"] == "port.place.ship"
    assert initial["state"]["conditions"] == {"port.condition.wet": 1}
    assert expired["state"]["conditions"] == {}
    assert any(x.get("result") == {"text": "Clear"} for x in initial["trace"])
    assert any(x.get("face") == {"symbol": "Glow"} for x in initial["trace"])
    assert any(x.get("left") == 3 for x in initial["trace"])
    draft["rules"]["values"][0]["initial"]["number"] = 2
    blocked = rehearse_authoring(draft, case)["receipts"][0]
    assert not blocked["accepted"] and "oil" in blocked["reason"]
    assert blocked["state"]["balances"] == {"ada.resource.oil": 2, "ada.track.light": 1}
    assert blocked["state"]["locations"] == case["locations"]


def test_rejection_after_random_draw_restores_stream_and_balances():
    draft = load(HERE / "harbour.json")
    case = load(HERE / "harbour-case.json")
    case["locations"]["ada"] = "port.place.ship"
    cmd = case["commands"][0]
    del cmd["positions"]
    case["commands"] = [cmd, cmd]
    first, retry = rehearse_authoring(draft, case)["receipts"]
    assert first == retry
    assert not first["accepted"] and "departure" in first["reason"]
    assert first["state"]["seed"] == case["seed"]
    assert first["state"]["balances"]["ada.resource.oil"] == 2
    assert any("die" in row and not row["forced"] for row in first["attempted_trace"])


def test_condition_modifies_a_later_action_then_expires_and_clock_fires_once():
    draft = load(HERE / "harbour.json")
    case = load(HERE / "harbour-case.json")
    rules = draft["rules"]
    rules["clocks"][0]["segments"] = 2
    proc = rules["procedures"][0]
    rules["procedures"].append({**proc, "id": "observe", "steps": [
        {"op": "lookup", "table": "port.table.sight", "input": {"read": "lamp.field.light"}},
        proc["steps"][-1],
    ]})
    rules["actions"].append({**rules["actions"][0], "id": "observe", "procedure": "ada.procedure.observe"})
    extra = {"kind": "play", "action": "ada.action.observe", "seat": "ada.seat.player"}
    case["commands"].insert(1, extra)
    case["commands"].append(extra)
    _, wet, _, dry = rehearse_authoring(draft, case)["receipts"]
    for result, expected in [(wet, 1), (dry, 2)]:
        assert result["accepted"]
        assert next(x["input"] for x in result["trace"] if "table" in x) == expected
        assert result["state"]["balances"]["ada.track.light"] == 5
        assert result["state"]["clocks"]["port.clock.tide"] == 2


def test_seat_automation_and_symbol_limits():
    draft = load(HERE / "harbour.json")
    case = load(HERE / "harbour-case.json")
    case["commands"][0]["seat"] = "bo.seat.player"
    assert rehearse_authoring(draft, case)["receipts"][0]["reason"] == "Wrong seat"
    case["commands"][0]["seat"] = "ada.seat.player"
    proc = draft["rules"]["procedures"][0]
    proc["automation_level"] = "assisted"
    pending = rehearse_authoring(draft, case)["receipts"][0]
    assert pending["accepted"] and pending["pending"]["prompt"] == "Confirm this action before it runs."
    assert pending["pending"]["options"] == [{"id": "proceed", "label": "Continue"}]
    case["commands"].insert(1, {
        "kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "proceed",
    })
    proc["steps"][-2]["die"] = "ada.die.signal"
    with pytest.raises(ProcedureError, match="NON_NUMERIC_DIE"):
        rehearse_authoring(draft, case)


def test_rejected_check_exposes_only_diagnostic_trace():
    draft = import_checks(load(PROFILE))["draft"]
    case = load(HERE / "bell-case.json")
    case["commands"][0]["positions"] = [20, 1]
    rejected, valid = rehearse_authoring(draft, case)["receipts"]
    assert not rejected["accepted"] and rejected["reason"] == "Unused forced position"
    assert rejected["attempted_trace"] and not rejected["trace"]
    assert rejected["outputs"] == rejected["captures"] == {}
    assert valid["accepted"] and valid["captures"]["roll"]["faces"] == [15]


def test_two_checks_share_one_engine_value_and_agree_with_python():
    profile = load(PROFILE)
    doc = profile["procedures"]
    doc["values"] = [{"id": "target", "label": "Target", "type": "number", "initial": 15}]
    first = doc["procedures"][0]
    first["steps"][0]["against"] = {"ref": "value.target"}
    doc["procedures"].append({**deepcopy(first), "id": "check-2"})
    case = load(HERE / "bell-case.json")
    case["commands"][1].update(action="actor.action.check-2", positions=[14])
    for target in (15, 14):
        doc["values"][0]["initial"] = target
        imported = import_checks(profile)
        assert imported["source_paths"]["settings.value.target"] == "/procedures/values/0/initial"
        draft = imported["draft"]
        assert len(draft["rules"]["values"]) == 1
        report = compile_authoring(draft)
        assert {"actor.action.check-1", "actor.action.check-2"} <= set(report["affected"]["settings.value.target"])
        result = rehearse_authoring(draft, case)
        for row, receipt in zip(doc["procedures"], result["receipts"], strict=True):
            legacy = run(doc, row["id"], {"actor": "ada"}, force={"roll": [14]})
            assert receipt["outputs"] == legacy["outputs"] == {"success": target == 14}
    doc["values"].clear()
    with pytest.raises(ProcedureError, match="missing number value.target"):
        import_checks(profile)
