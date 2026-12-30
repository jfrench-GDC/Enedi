from copy import deepcopy
from pathlib import Path

import pytest

from dmcore.author import RevisionConflict, document_revision, read_document, save_document
from dmcore.studio_author import _lock_from_door, apply_board, board_changes

from ._util import copy_scenario


def test_studio_board_check_save_and_stale_refusal(tmp_path):
    source = Path(__file__).resolve().parent / "python_games" / "scenarios" / "nightmare_dicebound.yaml"
    path = Path(copy_scenario(source, tmp_path, "dock.yaml"))
    path.write_text(path.read_text().replace("built_in: true\n", "", 1))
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


def test_catalog_check_tolerates_a_built_in_mismatch_and_save_refuses(tmp_path):
    source = Path(__file__).resolve().parent / "python_games" / "scenarios" / "ember_hollow.yaml"
    path = Path(copy_scenario(source, tmp_path, "ember.yaml"))
    before = {"title": "Ember Hollow", "starting": "the-square", "ruleset": "ember-lite", "built_in": True,
              "aims": [], "sheets": [], "places": [], "people": [], "items": [], "facts": [], "threats": []}
    after = {**before, "built_in": False}
    request = {"source": path.read_text(), "before": before, "after": after, "dry": True}
    assert apply_board(path, request)["ok"]
    with pytest.raises(ValueError, match="make a copy"):
        apply_board(path, {**request, "dry": False})
    saved = apply_board(path, {**request, "dry": False, "as_owner": True})
    assert saved["ok"]


def test_shared_save_rejects_stale_revision_and_changed_source(tmp_path):
    source = Path(__file__).resolve().parent / "python_games" / "scenarios" / "nightmare_dicebound.yaml"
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


def test_board_persists_scenario_art():
    current = {"title": "Test", "starting_location": "dock", "ruleset": "dicebound"}
    before = {"title": "Test", "starting": "dock", "ruleset": "dicebound",
              "description": "", "setup": "", "voice": "", "art": "",
              "places": [], "items": [], "facts": [], "threats": [], "sheets": [{"id": "pc"}],
              "aims": [], "people": []}
    after = {**before, "art": "library.yaml|KEYART_Temp_01.jpg"}
    changed = board_changes(current, before, after)
    assert changed["art"] == "library.yaml|KEYART_Temp_01.jpg"
    cleared = board_changes(current, after, {**after, "art": ""})
    assert cleared["art"] == ""


def test_board_removal_and_order_preserve_unprojected_rows_and_fields():
    current = {"npcs": [
        {"id": "first", "name": "First", "sheet_extra": {"unprojected": True}},
        {"id": "hidden", "name": "Not on the Board"},
        {"id": "second", "name": "Second"},
        {"id": "removed", "name": "Remove me"},
    ]}
    before = {"title": "Test", "starting": "dock", "ruleset": "dicebound",
              "description": "", "setup": "", "voice": "", "places": [],
              "items": [], "facts": [], "threats": [], "sheets": [], "aims": [],
              "people": [{"id": row["id"], "name": row["name"], "lines": [], "sounds": [],
                          "plea_dc": "", "knife_dc": ""}
                         for row in current["npcs"] if row["id"] != "hidden"]}
    after = {**before, "people": [before["people"][1], before["people"][0]]}
    changed = board_changes(current, before, after)
    assert [row["id"] for row in changed["npcs"]] == ["second", "hidden", "first"]
    assert changed["npcs"][-1]["sheet_extra"] == {"unprojected": True}
    current["objectives"] = [
        {"name": "First", "requires_fact": "first-fact"},
        {"name": "Second", "requires_fact": "second-fact"},
    ]
    before["aims"] = [{"name": "First", "origin": 0}, {"name": "Second", "origin": 1}]
    after["aims"] = [{"name": "Renamed Second", "origin": 1}, before["aims"][0]]
    revised = board_changes(current, before, after)["objectives"]
    assert revised == [
        {"name": "Renamed Second", "requires_fact": "second-fact"},
        {"name": "First", "requires_fact": "first-fact"},
    ]


def test_lock_from_door_item_and_fact_stay_and():
    lock = _lock_from_door({
        "locked": True,
        "opens_with": "booth-key",
        "requires_fact": "knows-code",
        "hint": "Need the key and the code.",
    })
    assert lock == {
        "hint": "Need the key and the code.",
        "requires_item": "booth-key",
        "requires_fact": "knows-code",
    }
    assert "any" not in lock


def test_lock_from_door_kiosk_key_or_force():
    lock = _lock_from_door({
        "locked": True,
        "opens_with": "kiosk-door-key",
        "hint": "The kiosk door is locked. Shoulder it (Brawn 2) or find the booth key.",
        "force": True,
        "force_label": "Shoulder the kiosk door",
        "force_ability": "Brawn",
        "force_tag": "smash",
        "force_dc": "12",
        "force_partial": "2",
        "force_cost_ability": "Brawn",
        "force_cost": "2",
        "force_fail": "You bounce off the kiosk door. The frame holds — your shoulder does not.",
        "force_partial_line": "You crash through the kiosk door — splinters and a hard jar of pain.",
        "force_success": "The kiosk door splinters inward. You step into the dark.",
        "force_partial_damage": "1",
        "force_fail_damage": "1",
    })
    assert lock["any"] == [
        {"requires_item": "kiosk-door-key"},
        {"requires_forced": True},
    ]
    assert lock["force"]["check"] == {"ability": "Brawn", "tag": "smash", "dc": 12, "partial": 2}
    assert lock["force"]["cost"] == {"Brawn": 2}
    assert lock["force"]["partial_effect"] == {"damage": 1}
    assert lock["force"]["fail_effect"] == {"damage": 1}
    assert lock["force"]["label"] == "Shoulder the kiosk door"


def test_board_doors_rewrite_exit_locks():
    current = {
        "locations": [{
            "id": "causeway",
            "name": "Causeway",
            "exits": ["the-kiosk"],
            "exit_locks": {"the-kiosk": {"hint": "old", "requires_item": "stale"}},
        }],
    }
    place = {
        "id": "causeway", "name": "Causeway", "description": "",
        "features": [], "clock": [], "layers": [], "ambience_triggers": [],
        "exits": ["the-kiosk"],
        "doors": [],
    }
    before = {
        "title": "Test", "starting": "causeway", "ruleset": "dicebound",
        "description": "", "setup": "", "voice": "",
        "places": [place], "people": [], "items": [], "facts": [],
        "threats": [], "sheets": [], "aims": [],
    }
    after = deepcopy(before)
    after["places"] = [{
        **place,
        "doors": [{
            "to": "the-kiosk",
            "locked": True,
            "opens_with": "kiosk-door-key",
            "opens_with_feature": "",
            "requires_fact": "",
            "hint": "Barred.",
            "force": True,
            "force_label": "Shoulder",
            "force_ability": "Brawn",
            "force_tag": "",
            "force_dc": "12",
            "force_partial": "",
            "force_cost_ability": "Brawn",
            "force_cost": "2",
            "force_fail": "",
            "force_partial_line": "",
            "force_success": "",
            "force_partial_damage": "1",
            "force_fail_damage": "1",
        }],
    }]
    changed = board_changes(current, before, after)
    lock = changed["locations"][0]["exit_locks"]["the-kiosk"]
    assert lock["hint"] == "Barred."
    assert lock["any"] == [{"requires_item": "kiosk-door-key"}, {"requires_forced": True}]
    assert lock["force"]["cost"] == {"Brawn": 2}
    unlocked = deepcopy(after)
    unlocked["places"][0]["doors"] = []
    cleared = board_changes(changed, after, unlocked)
    assert "exit_locks" not in cleared["locations"][0]


def _person_board(knife):
    row = {"id": "the-captain", "name": "The Skiffman", "lines": [], "sounds": [],
           "plea_dc": "", "knife_dc": "", "knife": knife}
    return {"title": "Test", "starting": "dock", "ruleset": "dicebound",
            "description": "", "setup": "", "voice": "", "places": [], "items": [],
            "facts": [], "threats": [], "sheets": [], "aims": [], "people": [row]}


_BLANK_KNIFE = {"ask_ability": "", "ask_cost": "", "force_ability": "", "force_dc": "",
                "force_cost": "", "force_needs_refusal": False}


def test_board_writes_the_skiffman_knife_routes_and_clears_them():
    current = {"npcs": [{"id": "the-captain", "name": "The Skiffman",
                         "lines": {"knife_dc": 12}}]}
    before = _person_board(dict(_BLANK_KNIFE))
    authored = {"ask_ability": "Insight", "ask_cost": "1", "force_ability": "Brawn",
                "force_dc": "12", "force_cost": "1", "force_needs_refusal": True}
    changed = board_changes(current, before, _person_board(authored))
    npc = changed["npcs"][0]
    assert npc["knife"] == {
        "ask": {"ability": "Insight", "cost": {"Insight": 1}},
        "force": {"ability": "Brawn", "cost": {"Brawn": 1}, "dc": 12, "needs_refusal": True},
    }
    # The ask DC stays where the engine reads it.
    assert npc["lines"] == {"knife_dc": 12}
    # An unchanged block is not rewritten at all.
    assert board_changes(current, _person_board(authored), _person_board(authored)) == {}
    cleared = board_changes({"npcs": [npc]}, _person_board(authored), _person_board(dict(_BLANK_KNIFE)))
    assert "knife" not in cleared["npcs"][0]


def test_board_refuses_a_knife_cost_that_is_not_a_number():
    current = {"npcs": [{"id": "the-captain", "name": "The Skiffman"}]}
    bad = {**_BLANK_KNIFE, "force_cost": "lots"}
    with pytest.raises(ValueError, match="whole number"):
        board_changes(current, _person_board(dict(_BLANK_KNIFE)), _person_board(bad))


def _aim(**extra):
    return {"origin": 0, "name": "Find Lodgings", "description": "Find out where he stayed.",
            "when": "start", "requires_fact": "", "update_fact": "", "update_text": "", **extra}


def test_an_aim_reword_writes_updates_and_clears_again():
    from dmcore.studio_author import _aims
    raw = [{"name": "Find Lodgings", "description": "Find out where he stayed."}]
    before = [_aim()]
    after = [_aim(update_fact="lodging-address", update_text="Go to  the Inn, Room 3.")]
    written = _aims(raw, before, after)
    assert written[0]["updates"] == [
        {"requires_fact": "lodging-address", "description": "Go to the Inn, Room 3."}]
    assert written[0]["description"] == "Find out where he stayed."
    cleared = _aims(written, after, [_aim()])
    assert "updates" not in cleared[0]


def test_an_aim_gate_fact_round_trips_and_extra_updates_survive():
    from dmcore.studio_author import _aims
    raw = [{"name": "A", "description": "x", "updates": [
        {"requires_fact": "f1", "description": "one"},
        {"requires_fact": "f2", "description": "two"}]}]
    before = [_aim(name="A", description="x", update_fact="f1", update_text="one")]
    after = [_aim(name="A", description="x", requires_fact="notes", update_fact="f3",
                  update_text="three")]
    written = _aims(raw, before, after)[0]
    assert written["requires_fact"] == "notes"
    assert [u["requires_fact"] for u in written["updates"]] == ["f3", "f2"]


def test_half_an_aim_reword_is_refused():
    from dmcore.studio_author import _aims
    with pytest.raises(ValueError):
        _aims([{"name": "Find Lodgings", "description": "d"}], [_aim()],
              [_aim(update_fact="lodging-address")])
