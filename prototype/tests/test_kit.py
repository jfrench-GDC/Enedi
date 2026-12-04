"""Ruleset Kit: templates, merge, promote, and profile round-trip."""
from __future__ import annotations

from dmcore import kit, systems


def test_normalize_empty_and_round_trip():
    assert kit.normalize_kit(None) == kit.empty_kit()
    assert kit.normalize_kit({}) == kit.empty_kit()
    filled = kit.normalize_kit({
        "items": {
            "rusty-key": {"name": "Rusty Key", "kind": "key", "effect": "opens chapel"},
            "bad": {"name": ""},
        },
        "npcs": {"mira": {"id": "mira", "name": "Mira", "personality": "wary"}},
    })
    assert "rusty-key" in filled["items"]
    assert filled["items"]["rusty-key"]["kind"] == "key"
    assert "bad" not in filled["items"]
    assert filled["npcs"]["mira"]["personality"] == "wary"
    assert filled["enemies"] == {}


def test_merge_template_instance_wins():
    template = {"id": "goblin", "name": "Goblin", "hp": 4, "ac": 12}
    instance = {"id": "goblin-1", "template_id": "goblin", "hp": 6, "name": ""}
    merged = kit.merge_template(instance, template)
    assert merged["id"] == "goblin-1"
    assert merged["hp"] == 6
    assert merged["ac"] == 12
    assert merged["name"] == "Goblin"
    assert merged["template_id"] == "goblin"


def test_promote_upsert():
    base = kit.empty_kit()
    base = kit.promote_entry(base, "items", {"id": "lantern", "name": "Lantern", "kind": "tool"})
    assert base["items"]["lantern"]["kind"] == "tool"
    base = kit.promote_entry(base, "items", {"id": "lantern", "name": "Brass Lantern", "kind": "tool"})
    assert base["items"]["lantern"]["name"] == "Brass Lantern"


def test_resolve_scenario_tables_fills_from_kit():
    kit_data = kit.normalize_kit({
        "items": {"chapel-key": {"name": "Chapel Key", "kind": "key", "effect": "opens"}},
        "enemies": {"fog-beast": {"name": "Fog Beast", "hp": 8, "ac": 13}},
        "npcs": {"watchman": {"name": "Watchman", "personality": "tired"}},
    })
    data = {
        "items": [{"id": "key-1", "template_id": "chapel-key", "at": "chapel"}],
        "npcs": [{"id": "npc-1", "template_id": "watchman", "personality": "alert"}],
        "encounters": [{
            "id": "ambush",
            "enemies": [{"id": "foe-1", "template_id": "fog-beast", "hp": 2}],
        }],
    }
    resolved = kit.resolve_scenario_tables(data, kit_data)
    assert resolved["items"][0]["name"] == "Chapel Key"
    assert resolved["items"][0]["at"] == "chapel"
    assert resolved["npcs"][0]["personality"] == "alert"
    assert resolved["npcs"][0]["name"] == "Watchman"
    assert resolved["encounters"][0]["enemies"][0]["ac"] == 13
    assert resolved["encounters"][0]["enemies"][0]["hp"] == 2


def test_save_profile_round_trips_kit(tmp_path, monkeypatch):
    monkeypatch.setattr(systems, "OVERLAY_DIR", tmp_path)
    posted = {
        "name": "Kit Test",
        "family": "blank",
        "kit": {
            "items": {"torch": {"name": "Torch", "kind": "tool", "effect": "light"}},
            "enemies": {"rat": {"name": "Rat", "hp": 1, "ac": 10}},
        },
    }
    saved = systems.save_profile(posted)
    assert saved["kit"]["items"]["torch"]["name"] == "Torch"
    again = systems.profile_for(saved["id"], book=True)
    assert again["kit"]["enemies"]["rat"]["hp"] == 1
    # Partial save keeps kit.
    kept = systems.save_profile({"id": saved["id"], "revision": again["revision"], "voice": "Keep kit"})
    assert kept["kit"]["items"]["torch"]["kind"] == "tool"
