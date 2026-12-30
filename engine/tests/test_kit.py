"""Ruleset Kit: templates, merge, promote, and profile round-trip."""
from __future__ import annotations

from pathlib import Path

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


def test_merge_template_never_lends_its_id_to_the_instance():
    merged = kit.merge_template({"name": "Red Townsman", "hp": 3}, {"id": "red-townsman", "name": "Red Townsman"})
    assert "id" not in merged
    assert merged["template_id"] == "red-townsman"


def test_every_shipped_scenario_row_has_a_kit_card(monkeypatch):
    """Each bundled enemy, item, and NPC links to a template in its ruleset Kit."""
    import glob
    import os

    import yaml

    here = os.path.join(os.path.dirname(__file__), "..", "scenarios")
    monkeypatch.setattr(systems, "OVERLAY_DIR", Path(here).parent / "rulesets")
    checked = 0
    for path in sorted(glob.glob(os.path.join(here, "*.yaml"))):
        doc = yaml.safe_load(open(path, encoding="utf-8")) or {}
        ruleset = doc.get("ruleset")
        if not ruleset:
            continue
        profile = systems.profile_for(ruleset)
        rows = [("items", r) for r in doc.get("items") or []]
        rows += [("npcs", r) for r in doc.get("npcs") or []]
        rows += [("enemies", e) for enc in doc.get("encounters") or [] for e in enc.get("enemies") or []]
        for kind, row in rows:
            tid = row.get("template_id")
            assert tid, (path, kind, row.get("id") or row.get("name"))
            template = kit.lookup(profile["kit"], kind, tid)
            assert template, (path, kind, tid)
            assert template["name"], (path, kind, tid)
            checked += 1
    assert checked >= 90


def test_catalog_templates_do_not_override_authored_entries():
    profile = systems.profile_for("dicebound")
    abomata = profile["kit"]["enemies"]["sealed-abomata"]
    assert abomata["tier"] == "boss"
    assert profile["kit"]["enemies"]["red-townsman"]["tier"] == "minion"
    assert profile["kit"]["items"]["jamerson-page-3"]["kind"] == "document"


def test_catalog_card_art_points_at_shipped_pictures():
    import glob
    import json
    import os

    root = os.path.join(os.path.dirname(__file__), "..")
    refs = 0
    for path in glob.glob(os.path.join(root, "dmcore", "catalog_kits", "*.json")):
        shipped = json.load(open(path, encoding="utf-8"))
        for table in shipped.values():
            for row in table.values():
                art = str(row.get("art") or "")
                if not art:
                    continue
                owner, name = art.split("|", 1)
                stem = owner.rsplit(".", 1)[0]
                found = [
                    os.path.join(root, "scenarios", f"{stem}.{kind}", name)
                    for kind in ("art", "portraits", "icons")
                ]
                assert any(os.path.isfile(p) for p in found), art
                refs += 1
    assert refs >= 6


def test_a_printed_label_does_not_rename_the_ability():
    from dmcore.engine import find_ability

    filled = kit.normalize_kit({
        "items": {
            "lantern": {
                "name": "Dock Lantern",
                "abilities": [{
                    "name": "decipher",
                    "label": "Read the mark",
                    "cost": {"Vision": 1},
                    "check": {"ability": "Vision", "dc": 12, "partial": 3, "tag": "perception"},
                }],
            },
        },
    })
    ability = filled["items"]["lantern"]["abilities"][0]
    assert ability["name"] == "decipher"
    assert ability["label"] == "Read the mark"
    card = {"abilities": [ability]}
    assert find_ability(card, "decipher")["name"] == "decipher"
    assert find_ability(card, "Read the mark") is None
    blank = kit.normalize_kit({
        "items": {
            "lantern": {
                "name": "Dock Lantern",
                "abilities": [{"name": "decipher", "label": "   "}],
            },
        },
    })
    assert "label" not in blank["items"]["lantern"]["abilities"][0]


def test_an_explicit_scenario_ability_wins_over_the_template():
    template = {
        "id": "lantern",
        "name": "Dock Lantern",
        "abilities": [{"name": "decipher", "check": {"ability": "Vision", "dc": 14, "partial": 3}}],
    }
    explicit = {
        "id": "lantern",
        "template_id": "lantern",
        "abilities": [{"name": "decipher", "check": {"ability": "Vision", "dc": 12, "partial": 3}}],
    }
    merged = kit.merge_template(explicit, template)
    assert merged["id"] == "lantern"
    assert merged["template_id"] == "lantern"
    assert merged["abilities"][0]["check"]["dc"] == 12
    inherited = kit.merge_template({"id": "spare", "template_id": "lantern"}, template)
    assert inherited["id"] == "spare"
    assert inherited["abilities"][0]["check"]["dc"] == 14
