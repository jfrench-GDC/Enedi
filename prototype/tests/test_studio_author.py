from copy import deepcopy
from pathlib import Path

import pytest

from dmcore.author import RevisionConflict, document_revision, read_document, save_document
from dmcore.studio_author import apply_board

from ._util import copy_scenario


def test_studio_board_check_save_and_stale_refusal(tmp_path):
    source = Path(__file__).resolve().parents[1] / "scenarios" / "nightmare_dicebound.yaml"
    path = Path(copy_scenario(source, tmp_path, "dock.yaml"))
    journal = tmp_path / "minster_journal.yaml"
    original = read_document(str(path))
    journal_bytes = journal.read_bytes()
    before = {
        "title": original["title"], "description": original.get("description", ""),
        "setup": original.get("setup", ""), "voice": original.get("voice", ""),
        "starting": original["starting_location"], "ruleset": original["ruleset"],
        "aims": [], "sheets": [], "places": [
            {"id": row["id"], "name": row["name"], "description": row.get("description", ""),
             "features": [], "clock": [], "layers": [], "doors": [], "ambience_triggers": []}
            for row in original["locations"]
        ],
        "people": [], "items": [], "facts": [], "threats": [],
    }
    after = deepcopy(before)
    after["title"] = "Studio playtest"
    after["places"][0]["description"] = "Edited from the Board."
    request = {"source": path.read_text(), "before": before, "after": after, "dry": True}
    assert apply_board(path, request)["ok"]
    assert path.read_text() == request["source"]
    saved = apply_board(path, {**request, "dry": False})
    assert saved["ok"]
    reopened = read_document(str(path))
    assert saved["revision"] == document_revision(str(path), reopened)
    assert reopened["title"] == "Studio playtest"
    assert reopened["locations"][0] == {**original["locations"][0], "description": "Edited from the Board."}
    assert reopened["party"] == original["party"]
    assert journal.read_bytes() == journal_bytes
    with pytest.raises(ValueError, match="changed on disk"):
        apply_board(path, {**request, "dry": False})


def test_shared_save_rejects_stale_revision_and_changed_source(tmp_path):
    source = Path(__file__).resolve().parents[1] / "scenarios" / "nightmare_dicebound.yaml"
    path = Path(copy_scenario(source, tmp_path, "dock.yaml"))
    original = path.read_text()
    revision = document_revision(str(path), read_document(str(path)))
    path.write_text(original + "\n# a source-only edit\n")
    with pytest.raises(RevisionConflict, match="changed on disk"):
        save_document(str(path), {"title": "Stale Board"}, expected_revision=revision,
                      expected_source=original)
    assert save_document(str(path), {"title": "First editor"}, expected_revision=revision)["ok"]
    with pytest.raises(RevisionConflict, match="scenario changed"):
        save_document(str(path), {"title": "Second editor"}, expected_revision=revision)
    assert read_document(str(path))["title"] == "First editor"
