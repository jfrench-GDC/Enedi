"""Ruleset Kit: templates, merge, promote, and profile round-trip."""
from __future__ import annotations

from dmcore import kit, systems


def test_normalize_empty_and_round_trip():
    empty = kit.empty_kit()
    assert kit.normalize_kit(None)["items"] == {}
    assert kit.normalize_kit({})["kinds"]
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
    assert filled["faces"] == {}
    assert empty["kinds"][0]["id"] == "items"


def test_custom_kinds_spells_and_species():
    filled = kit.normalize_kit({
        "kinds": [
            {"id": "items", "label": "Items", "editor": "items"},
            {
                "id": "spells",
                "label": "Spells",
                "editor": "generic",
                "fields": ["level", "school", "summary", "notes", "art"],
            },
            {
                "id": "species",
                "label": "Species",
                "fields": ["size", "traits", "notes", "art"],
            },
        ],
        "tables": {
            "spells": {
                "mage-hand": {
                    "name": "Mage Hand",
                    "level": "cantrip",
                    "school": "conjuration",
                    "summary": "A spectral hand appears.",
                },
            },
            "species": {
                "elf": {"name": "Elf", "size": "Medium", "traits": "Darkvision"},
            },
        },
    })
    ids = [row["id"] for row in filled["kinds"]]
    assert "spells" in ids
    assert "species" in ids
    assert filled["tables"]["spells"]["mage-hand"]["school"] == "conjuration"
    assert kit.lookup(filled, "spells", "mage-hand")["name"] == "Mage Hand"
    assert kit.lookup(filled, "species", "elf")["traits"] == "Darkvision"


def test_normalize_preserves_dicebound_abilities():
    filled = kit.normalize_kit({
        "items": {
            "knife": {
                "name": "Fisher's Knife",
                "kind": "weapon",
                "abilities": [
                    {
                        "name": "quick_slash",
                        "cost": {"Finesse": 1},
                        "effect": {"damage": "1d4", "status": "Bleeding", "status_rounds": 2},
                    },
                ],
            },
        },
        "enemies": {
            "abomata": {
                "name": "Abomata",
                "hp": 22,
                "ac": 14,
                "tier": "boss",
                "resist": {"cut": 2},
                "vuln": {"pierce": 1},
                "attack_table": [
                    {"band": "2-12", "name": "Crush", "damage": "1d6", "line": "Bulk."},
                ],
                "weak_points": [
                    {"id": "seal", "name": "seal", "ac_mod": -3, "vuln": {"pierce": 2}},
                ],
                "body_shot": "glance",
            },
        },
        "faces": {
            "items": {
                "id": "items",
                "kind": "items",
                "label": "Item card",
                "w": 240,
                "h": 336,
                "slots": [
                    {"id": "title", "label": "Title", "bind": "name", "x": 0.1, "y": 0.1, "w": 0.8, "h": 0.1},
                ],
            },
        },
    })
    ability = filled["items"]["knife"]["abilities"][0]
    assert ability["name"] == "quick_slash"
    assert ability["cost"] == {"Finesse": 1}
    assert ability["effect"]["damage"] == "1d4"
    assert ability["effect"]["status"] == "Bleeding"
    foe = filled["enemies"]["abomata"]
    assert foe["resist"] == {"cut": 2}
    assert foe["vuln"] == {"pierce": 1}
    assert foe["attack_table"][0]["name"] == "Crush"
    assert foe["weak_points"][0]["ac_mod"] == -3
    assert foe["body_shot"] == "glance"
    assert filled["faces"]["items"]["slots"][0]["bind"] == "name"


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
