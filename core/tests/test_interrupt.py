import json
import sqlite3
from concurrent.futures import ThreadPoolExecutor
from copy import deepcopy
from pathlib import Path

import pytest

from dmcore.authoring_rehearsal import answer_rehearsal, reopen_rehearsal, save_rehearsal
from dmcore.core_bridge import compile_authoring, rehearse_authoring
from dmcore.procedures import ProcedureError


@pytest.fixture
def signal():
    def load(name):
        return json.loads(Path(__file__).with_name(name).read_text(encoding="utf-8"))
    doc, case = load("harbour.json"), load("signal-case.json")
    # These cases answer the nested choice. The availability guard is tested separately.
    doc["rules"]["procedures"][2].pop("available", None)
    return doc, case


def test_nested_reply_commits_once(signal):
    doc, case = signal
    play, answer = case["commands"]
    case["commands"] = [play, dict(answer, seat=play["seat"]), dict(answer, ticket=8),
                        dict(answer, option="invented"), {"kind": "end_turn"}, answer, answer]
    first, *bad, done, duplicate = rehearse_authoring(doc, case)["receipts"]
    assert first["pending"] == {"ticket": 1, "seat": "bo.seat.player",
                                "prompt": "How should we signal?", "options": [
                                    {"id": "flash", "label": "Flash the lantern"},
                                    {"id": "cover", "label": "Cover the lantern"}]}
    assert [r["reason"] for r in bad] == ["Wrong seat", "Stale choice", "Unknown option", "Choice pending"]
    for row in [first, *bad]:
        assert row["state"]["balances"]["ada.resource.oil"] == 3
        assert row["state"]["clocks"]["port.clock.tide"] == 0
        assert row["pending"] == first["pending"]
        assert not row["captures"] and not row["outputs"] and not row["trace"]
    assert done["accepted"] and done["outputs"] == {"lit": True}
    assert done["state"]["balances"] == {"ada.resource.oil": 2, "ada.track.light": 2}
    assert done["state"]["clocks"]["port.clock.tide"] == 1
    assert sum("die" in e for e in done["trace"]) == 1
    assert duplicate["reason"] == "No pending choice" and duplicate["state"] == done["state"]


def test_cancel_and_failed_branch_restore_random_stream(signal):
    doc, case = signal
    play, answer = case["commands"]
    del play["positions"]
    cancel = {"kind": "cancel", "seat": answer["seat"], "ticket": 1}
    case["commands"] = [play, cancel, play, dict(answer, ticket=3, option="cover")]
    first, cancelled, again, done = rehearse_authoring(doc, case)["receipts"]
    assert first["state"] == cancelled["state"] == again["state"]
    assert cancelled["reason"] == "Cancelled" and done["state"]["balances"]["ada.track.light"] == 0
    assert next(e for e in cancelled["attempted_trace"] if "die" in e) == next(
        e for e in done["trace"] if "die" in e)
    doc["rules"]["tracks"][0]["initial"] = 0
    failed = rehearse_authoring(doc, case)["receipts"]
    assert failed[-1]["state"] == failed[0]["state"] and not failed[-1]["accepted"]
    assert not failed[-1]["outputs"] and not failed[-1].get("pending")


def test_save_reopen_two_stops_and_pin_original_draft(signal, tmp_path):
    doc, case = signal
    proc = doc["rules"]["procedures"][3]
    proc["steps"].append(deepcopy(proc["steps"][0]))
    case["commands"].pop()
    path = tmp_path / "cases.sqlite"
    first = save_rehearsal(path, doc, case)
    doc["rules"]["tracks"][0]["initial"] = 5
    key = first["id"]
    assert reopen_rehearsal(path, key) == first
    def answer(n):
        return answer_rehearsal(path, key, seat="bo.seat.player", ticket=n, option="flash")
    next_stop = answer(1)
    assert next_stop["receipt"]["pending"]["ticket"] == 2
    with pytest.raises(ProcedureError, match="Stale choice"):
        answer(1)
    assert reopen_rehearsal(path, key) == next_stop
    final = answer(2)
    assert final["receipt"]["state"]["balances"]["ada.track.light"] == 3
    assert final == reopen_rehearsal(path, key)
    with sqlite3.connect(path) as db:
        db.execute("UPDATE author_rehearsals SET document=?", (json.dumps(doc),))
    with pytest.raises(ProcedureError, match="replay mismatch"):
        reopen_rehearsal(path, key)


def test_two_writers_one_receipt(signal, tmp_path):
    doc, case = signal
    case["commands"].pop()
    path = tmp_path / "cases.sqlite"
    key = save_rehearsal(path, doc, case)["id"]
    def submit(option):
        try:
            return answer_rehearsal(path, key, seat="bo.seat.player", ticket=1, option=option)
        except ProcedureError as exc:
            assert str(exc) in {"Stale choice", "No pending choice"}
    with ThreadPoolExecutor(max_workers=2) as pool:
        winners = [v for v in pool.map(submit, ["flash", "cover"]) if v]
    assert winners == [reopen_rehearsal(path, key)]


def test_bad_choice_references_and_duplicate_ids_block_compilation(signal):
    doc, _ = signal
    choice = doc["rules"]["procedures"][3]["steps"][0]
    choice["seat"] = "missing"
    choice["options"][1]["id"] = "flash"
    choice["options"][0]["effects"][0]["procedure"] = "unknown"
    report = compile_authoring(doc)
    assert not report["plan"]
    assert {e["path"].split("/steps/0/")[-1] for e in report["diagnostics"]} >= {
        "seat", "options/1/id", "options/0/effects/0/procedure"}


def test_same_prompt_different_hidden_draw_cannot_resume(signal, tmp_path):
    doc, case = signal
    case["commands"].pop()
    path = tmp_path / "cases.sqlite"
    first = save_rehearsal(path, doc, case)
    case["commands"][0]["positions"] = [1]
    changed = rehearse_authoring(doc, case)["receipts"][0]
    assert changed["pending"] == first["receipt"]["pending"]
    assert changed["checkpoint"] != first["receipt"]["checkpoint"]
    with sqlite3.connect(path) as db:
        db.execute("UPDATE author_rehearsals SET inputs=?", (json.dumps(case),))
    with pytest.raises(ProcedureError, match="replay mismatch"):
        answer_rehearsal(path, first["id"], seat="bo.seat.player", ticket=1, option="flash")
