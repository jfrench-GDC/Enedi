"""Compare saved v1 checks with the typed Rust rehearsal, then mutate the draft."""
import json
from copy import deepcopy
from pathlib import Path

import pytest

from dmcore.core_bridge import RUST, compile_authoring, import_checks, rehearse_authoring, run as execute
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
        played = execute(RUST, profile["procedures"], "check-1", {"actor": "ada"}, force={"roll": [pos]})
        result = receipt["trace"][-1]
        assert receipt["accepted"]
        assert receipt["outputs"] == result["outputs"] == legacy["outputs"] == played["outputs"]
        assert receipt["captures"]["roll"]["faces"] == legacy["captures"]["roll"]["faces"] == played["captures"]["roll"]["faces"]
        margin = legacy["captures"]["roll"]["readings"]["margin"]
        assert receipt["captures"]["roll"]["readings"]["margin"] == result["margin"] == margin
        assert played["captures"]["roll"]["readings"]["margin"] == margin
        assert result["value"] == legacy["captures"]["roll"]["faces"][0]
        assert result["margin"] == margin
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
    row["steps"][0]["explode"] = "yes"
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
    assert blocked["state"]["balances"] == {"ada.resource.oil": 3, "ada.track.light": 1}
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
    assert first["state"]["balances"]["ada.resource.oil"] == 3
    assert any("die" in row and not row["forced"] for row in first["attempted_trace"])


def test_condition_modifies_a_later_action_then_expires_and_clock_fires_once():
    draft = load(HERE / "harbour.json")
    case = load(HERE / "harbour-case.json")
    rules = draft["rules"]
    rules["clocks"][0]["segments"] = 2
    proc = rules["procedures"][0]
    rules["procedures"].append({**proc, "id": "observe", "costs": [], "steps": [
        {"op": "lookup", "table": "port.table.sight", "input": {"read": "lamp.field.light"}},
        proc["steps"][-1],
    ]})
    rules["actions"].append({**rules["actions"][0], "id": "observe", "procedure": "ada.procedure.observe"})
    extra = {"kind": "play", "action": "ada.action.observe", "seat": "ada.seat.player", "target": "bo"}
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


def _harbour():
    return load(HERE / "harbour.json"), load(HERE / "harbour-case.json")


def test_procedure_cost_is_paid_and_a_failed_guard_keeps_the_opening_state():
    doc, case = _harbour()
    board = doc["rules"]["procedures"][0]
    board["available"]["right"]["literal"] = 9
    refused = rehearse_authoring(doc, case)["receipts"][0]
    assert refused["reason"] == "Requirement not met" and not refused["accepted"]
    assert refused["state"]["balances"]["ada.resource.oil"] == 3
    assert refused["state"]["balances"]["ada.track.light"] == 1
    board["available"]["right"]["literal"] = 0
    paid = rehearse_authoring(doc, case)["receipts"][0]
    assert paid["accepted"] and paid["state"]["balances"]["ada.resource.oil"] == 0
    board["costs"] = []
    spared = rehearse_authoring(doc, case)["receipts"][0]
    assert spared["accepted"] and spared["state"]["balances"]["ada.resource.oil"] == 1


def test_signal_stays_closed_until_warn_has_finished():
    doc, _case = _harbour()
    case = {"seed": 3, "commands": [
        {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.signal", "positions": [2]},
    ]}
    refused = rehearse_authoring(doc, case)["receipts"][0]
    assert refused["reason"] == "Requirement not met" and not refused["accepted"]
    assert refused["state"]["balances"]["ada.resource.oil"] == 3
    doc["rules"]["procedures"].append({
        "owner": "ada", "id": "notice", "access": "player", "automation_level": "automated",
        "steps": [{"op": "effect", "effect": {"op": "call", "procedure": "port.procedure.warn"}}],
    })
    doc["rules"]["actions"].append({
        "owner": "ada", "id": "notice", "procedure": "ada.procedure.notice", "seat": "ada.seat.player",
    })
    case["commands"].insert(0, {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.notice"})
    opened, ready = rehearse_authoring(doc, case)["receipts"]
    assert opened["accepted"] and "port.procedure.warn" in opened["state"]["done"]
    assert ready["accepted"] and ready["pending"]["seat"] == "bo.seat.player"


def test_a_nested_check_feeds_its_own_branch_and_a_manual_helper_can_pause():
    doc, case = _harbour()
    rules = doc["rules"]
    rules["procedures"].append({
        "owner": "port", "id": "branch", "access": "helper", "automation_level": "manual",
        "steps": [
            {"op": "check", "die": "ada.die.toss", "against": {"literal": 2},
             "capture": "inner", "output": "lit"},
            {"op": "when", "output": "lit",
             "pass": [{"op": "adjust", "account": "ada.track.light", "delta": {"literal": 1}}],
             "fail": [{"op": "adjust", "account": "ada.track.light", "delta": {"literal": -1}}]},
        ],
    })
    board = rules["procedures"][0]
    board["costs"] = []
    board.pop("available", None)
    board["automation_level"] = "assisted"
    board["steps"] = [
        {"op": "check", "die": "ada.die.toss", "against": {"literal": 2},
         "capture": "outer", "output": "lit"},
        {"op": "effect", "effect": {"op": "call", "procedure": "port.procedure.branch"}},
    ]
    case["commands"] = [
        {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.board", "target": "bo", "positions": [1, 2]},
        {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "proceed"},
        {"kind": "answer", "seat": "ada.seat.player", "ticket": 2, "option": "proceed"},
    ]
    root, helper, done = rehearse_authoring(doc, case)["receipts"]
    assert root["pending"]["prompt"] == "Confirm this action before it runs."
    assert helper["pending"]["seat"] == "ada.seat.player"
    assert helper["pending"]["prompt"] == "This action waits for you before it runs."
    assert done["accepted"]
    # Face 1 misses at the root. Face 2 hits inside the helper, so the branch adds light.
    assert done["state"]["balances"]["ada.track.light"] == 2
    assert done["outputs"] == {"lit": False}
    assert set(done["captures"]) == {"outer", "inner"}


def test_adjudicated_release_belongs_to_the_gm_and_cancel_spends_nothing():
    doc, case = _harbour()
    doc["rules"]["seats"].append({"owner": "port", "id": "gm", "role": "gm"})
    board = doc["rules"]["procedures"][0]
    board["automation_level"] = "adjudicated"
    case["commands"] = [case["commands"][0]]
    pending = rehearse_authoring(doc, case)["receipts"][0]
    assert pending["pending"]["seat"] == "port.seat.gm"
    assert pending["pending"]["prompt"] == "Approve this action before it runs."
    case["commands"].append({
        "kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "proceed",
    })
    refused = rehearse_authoring(doc, case)["receipts"][1]
    assert refused["reason"] == "Wrong seat" and refused["pending"]["seat"] == "port.seat.gm"
    case["commands"][-1] = {"kind": "cancel", "seat": "port.seat.gm", "ticket": 1}
    cancelled = rehearse_authoring(doc, case)["receipts"][1]
    assert cancelled["reason"] == "Cancelled" and not cancelled["accepted"]
    assert cancelled["state"]["balances"]["ada.resource.oil"] == 3
    assert "pending" not in cancelled


def test_a_condition_survives_a_replay_and_expires_on_the_next_turn():
    doc, case = _harbour()
    held = rehearse_authoring(doc, case)
    again = rehearse_authoring(doc, case)
    assert again == held
    wet = held["receipts"][0]["state"]["conditions"]["port.condition.wet"]
    assert wet == 1
    case["commands"] = [case["commands"][0]]
    still = rehearse_authoring(doc, case)["receipts"][0]
    assert still["accepted"] and still["state"]["conditions"]["port.condition.wet"] == 1
    case["commands"].append({"kind": "end_turn"})
    expired = rehearse_authoring(doc, case)["receipts"][1]
    assert expired["accepted"] and expired["state"]["conditions"] == {}
    assert any(row.get("expired") == "port.condition.wet" for row in expired["trace"])


def test_authored_extra_faces_compile_rehearse_and_reject_nonterminating_rules():
    from dmcore.core_bridge import host_plan

    profile = load(PROFILE)
    row = profile["procedures"]["procedures"][0]
    row["steps"][0]["explode"] = True
    draft = import_checks(profile)["draft"]
    step = draft["rules"]["procedures"][0]["steps"][0]
    assert step["again"] == 20
    step["again"] = 18
    case = load(HERE / "bell-case.json")
    case["commands"][0]["positions"] = [18, 19, 2]
    case["commands"][1]["positions"] = [14]
    report = compile_authoring(draft)
    assert report["diagnostics"] == []
    assert host_plan(draft)["plan"]["procedures"][0]["steps"][0]["again"] == 18
    passed, missed = rehearse_authoring(draft, case)["receipts"]
    assert passed["captures"]["roll"]["faces"] == [18, 19, 2]
    assert passed["captures"]["roll"]["readings"]["margin"] == 24
    assert passed["outputs"] == {"success": True}
    assert missed["outputs"] == {"success": False}
    case["commands"][0]["positions"] = [20] * 81
    refused = rehearse_authoring(draft, case)["receipts"][0]
    assert not refused["accepted"] and refused["reason"] == "Explosion limit exceeded"
    for invalid in (1, 21):
        step["again"] = invalid
        rejected = compile_authoring(draft)
        assert not rejected.get("plan") and not rejected.get("host")
        assert any(d["path"].endswith("/again") for d in rejected["diagnostics"])
