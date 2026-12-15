"""A procedure's source follows its id, and a changed setting marks the hash stale."""

import json

from dmcore.procedures import dispatch
from dmcore.systems import profile_for


def _open(doc):
    return next(row for row in doc["procedures"] if row["id"] == "open_pool")


def test_a_renamed_reordered_rule_keeps_its_source_and_a_new_setting_is_stale():
    doc = profile_for("dicebound")["procedures"]
    proc = _open(doc)
    reaction = next(step for step in proc["steps"] if step.get("resource") == "reaction")
    from dmcore.sources import step_identity
    identity = step_identity(reaction)
    before = dispatch({
        "command": "source", "document": doc, "procedure": "open_pool",
        "mechanics": {"reactions_per_round": 1},
    })
    assert before["id"] == "open_pool"
    assert before["path"] == "dmcore/procedure_sets.py"
    assert not before["path"].startswith("/")
    assert "Users" not in json.dumps(before)
    assert "line" not in before
    assert before["stale"] is False
    assert before["steps"][-1]["identity"] == identity
    assert before["steps"][-1]["index"] == 4

    proc["label"] = "Situational check"
    steps = proc["steps"]
    steps[-1], steps[-2] = steps[-2], steps[-1]
    moved = dispatch({
        "command": "source", "document": doc, "procedure": "open_pool",
        "step": identity,
        "mechanics": {"reactions_per_round": 1},
        "recorded_file": before["file"],
    })
    assert moved["id"] == "open_pool"
    assert moved["step"]["identity"] == identity
    assert moved["step"]["index"] == 3
    assert moved["stale"] is False

    stale = dispatch({
        "command": "source", "document": doc, "procedure": "open_pool",
        "step": identity,
        "mechanics": {"reactions_per_round": 2},
        "recorded_file": before["file"],
    })
    assert stale["id"] == "open_pool"
    assert stale["step"]["identity"] == identity
    assert stale["symbol"] == "dicebound_set"
    assert stale["stale"] is True
    assert "line" not in stale


def test_a_label_is_not_a_source_and_a_foreign_hash_is_stale():
    doc = profile_for("dicebound")["procedures"]
    missing = dispatch({"command": "source", "document": doc, "procedure": "Open the pool"})
    assert missing["error"] == "no procedure"
    foreign = dispatch({
        "command": "source", "document": doc, "procedure": "open_pool",
        "mechanics": {"reactions_per_round": 1},
        "recorded_file": "0" * 64,
    })
    assert foreign["stale"] is True
    assert foreign["symbol"] == "dicebound_set"
    assert "line" not in foreign
    assert "span" not in foreign


def test_an_authored_rule_names_its_document_and_not_the_native_file():
    doc = {"version": 1, "procedures": [{
        "id": "check-1", "label": "Check",
        "steps": [{"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 20}],
    }]}
    hit = dispatch({
        "command": "source", "document": doc, "procedure": "check-1",
        "mechanics": {"reactions_per_round": 9},
    })
    assert hit["id"] == "check-1"
    assert hit["path"] == "procedures.check-1"
    assert hit["file"] == ""
    assert hit["stale"] is False
