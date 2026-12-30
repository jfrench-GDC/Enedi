"""Saved content import: an unknown format is refused, authoring_v2 round-trips.

Credits, stable references, and asset file names stay on the imported document.
The compiler still receives the ruleset without those pipeline fields, and the
played seats are the seats the file named. An asset path that leaves the file
is refused and nothing is imported.
"""
import json
import os

import pytest

from dmcore.core_bridge import AUTHORING_FORMAT, compile_authoring

enedi_core = pytest.importorskip("enedi_core")


def empty_rules():
    return {
        name: []
        for name in (
            "owners",
            "fields",
            "facts",
            "tracks",
            "resources",
            "dice",
            "zones",
            "decks",
            "object_types",
            "templates",
            "places",
            "connections",
            "climates",
            "conditions",
            "clocks",
            "tables",
            "values",
            "procedures",
            "actions",
            "seats",
            "book_entries",
            "book_links",
        )
    }


def bell():
    rules = empty_rules()
    rules["owners"] = [{"id": "ada", "scope": "character"}]
    rules["resources"] = [
        {"id": "hope", "owner": "ada", "min": 0, "max": 3, "initial": 1}
    ]
    rules["procedures"] = [
        {
            "id": "search",
            "owner": "ada",
            "access": "player",
            "steps": [{"op": "remember", "amount": {"literal": 1}, "output": "spare"}],
        }
    ]
    rules["seats"] = [{"id": "player", "owner": "ada", "role": "player"}]
    rules["book_entries"] = [{"chapter": "play", "id": "search"}]
    rules["book_links"] = [
        {
            "procedure": "ada.procedure.search",
            "chapter": "play",
            "entry": "search",
        }
    ]
    return {
        "format": AUTHORING_FORMAT,
        "credit": {
            "designer": "Mira Holt",
            "author": "Mira Holt",
            "developer": "Enedi",
        },
        "references": [
            {"id": "ada.procedure.search", "kind": "procedure"},
            {"id": "play/search", "kind": "book"},
            {"id": "ada.seat.player", "kind": "seat"},
        ],
        "rules": rules,
        "presentation": {"title": "Bell", "labels": {}, "advice": [], "panels": []},
    }


def report(text):
    return json.loads(enedi_core.import_saved(text))


def test_unknown_saved_format_is_refused():
    unknown = report("format: pack_v0\nid: bell\n")
    missing = report("id: bell\ntitle: Bell\n")
    for body in (unknown, missing):
        assert body["ok"] is False
        assert "document" not in body
        diagnostic = body["diagnostics"]
        assert len(diagnostic) == 1
        assert set(diagnostic[0]) == {"path", "code", "message"}
        assert diagnostic[0]["path"] == "/format"
        assert diagnostic[0]["code"] == "UNKNOWN_FORMAT"
        assert AUTHORING_FORMAT in diagnostic[0]["message"]
        assert "not imported" in diagnostic[0]["message"]
    assert 'unknown format "pack_v0"' in unknown["diagnostics"][0]["message"]
    assert "Change format" in unknown["diagnostics"][0]["message"]
    assert missing["diagnostics"][0]["message"].startswith(
        f"missing format; expected {AUTHORING_FORMAT}."
    )


def test_authoring_v2_yaml_and_json_round_trip_credits_references_and_seats():
    source = bell()
    imported = report(json.dumps(source))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert document["format"] == AUTHORING_FORMAT
    assert document["credit"]["designer"] == "Mira Holt"
    assert document["credit"]["author"] == "Mira Holt"
    assert document["credit"]["developer"] == "Enedi"
    assert "publisher" not in document["credit"]
    assert document["references"][0]["id"] == "ada.procedure.search"
    assert document["references"][1]["id"] == "play/search"
    assert document["references"][2]["id"] == "ada.seat.player"
    assert document["rules"]["resources"][0]["initial"] == 1
    assert document["rules"]["seats"] == [{"id": "player", "owner": "ada", "role": "player"}]
    assert document["rules"]["book_links"][0]["procedure"] == "ada.procedure.search"

    exported_json = json.loads(enedi_core.export_saved(json.dumps(document), "json"))
    exported_yaml = json.loads(enedi_core.export_saved(json.dumps(document), "yaml"))
    assert exported_json["ok"] is True
    assert exported_yaml["ok"] is True
    assert exported_json["encoding"] == "json"
    assert exported_yaml["encoding"] == "yaml"
    assert report(exported_json["body"])["document"] == document
    assert report(exported_yaml["body"])["document"] == document

    ruleset = {
        key: value
        for key, value in document.items()
        if key not in ("credit", "references")
    }
    compiled = compile_authoring(ruleset)
    assert compiled["diagnostics"] == []
    assert compiled["plan"]["rules"]["seats"] == document["rules"]["seats"]
    assert compiled["plan"]["rules"]["procedures"][0]["id"] == "search"


def with_cover(source):
    document = json.loads(json.dumps(source))
    document["assets"] = [
        {
            "id": "cover",
            "kind": "image",
            "ref": "bell.yaml|Cover.png",
            "credit": {"designer": "Mira Holt", "author": "Mira Holt"},
        },
        {"id": "door", "kind": "audio", "ref": "door.ogg"},
    ]
    document["references"] = [
        *document["references"],
        {"id": "cover", "kind": "asset"},
    ]
    return document


def test_asset_refs_round_trip_credits_and_the_named_seats():
    imported = report(json.dumps(with_cover(bell())))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert document["assets"][0]["id"] == "cover"
    assert document["assets"][0]["kind"] == "image"
    assert document["assets"][0]["ref"] == "bell.yaml|Cover.png"
    assert document["assets"][0]["credit"]["designer"] == "Mira Holt"
    assert document["assets"][0]["credit"]["author"] == "Mira Holt"
    assert "publisher" not in document["assets"][0]["credit"]
    assert document["assets"][1]["ref"] == "door.ogg"
    assert "credit" not in document["assets"][1]
    assert document["references"][3] == {"id": "cover", "kind": "asset"}
    assert document["credit"]["designer"] == "Mira Holt"
    assert document["rules"]["seats"] == [
        {"id": "player", "owner": "ada", "role": "player"}
    ]

    exported = json.loads(enedi_core.export_saved(json.dumps(document), "json"))
    assert exported["ok"] is True, exported
    assert report(exported["body"])["document"] == document

    ruleset = {
        key: value
        for key, value in document.items()
        if key not in ("credit", "references", "assets")
    }
    compiled = compile_authoring(ruleset)
    assert compiled["diagnostics"] == []
    assert compiled["plan"]["rules"]["seats"] == document["rules"]["seats"]
    assert "assets" not in compiled["plan"]
    assert "assets" not in compiled["plan"]["rules"]
    ruleset["assets"] = document["assets"]
    with pytest.raises(Exception) as refused:
        compile_authoring(ruleset)
    assert "assets" in str(refused.value)


def test_an_unsafe_or_unknown_asset_ref_is_refused():
    def refuse(**patch):
        document = with_cover(bell())
        for key, value in patch.items():
            document["assets"][0][key] = value
        body = report(json.dumps(document))
        assert body["ok"] is False
        assert "document" not in body
        return body["diagnostics"][0]

    path = refuse(ref="../Cover.png")
    assert path["code"] == "UNSAFE_ASSET"
    assert path["path"] == "/assets/0/ref"
    assert "not imported" in path["message"]

    web = refuse(ref="https://example.com/Cover.png")
    assert web["code"] == "UNSAFE_ASSET"
    assert "web address" in web["message"]

    kind = refuse(kind="pdf")
    assert kind["code"] == "UNSUPPORTED_ASSET"
    assert kind["path"] == "/assets/0/kind"
    assert "image or audio" in kind["message"]

    wrong = refuse(ref="bell.yaml|note.mp3")
    assert wrong["code"] == "UNSUPPORTED_ASSET"
    assert "png, jpg, jpeg, webp, or gif" in wrong["message"]

    document = with_cover(bell())
    document["assets"][1]["id"] = "cover"
    duplicate = report(json.dumps(document))
    assert duplicate["ok"] is False
    assert "document" not in duplicate
    assert duplicate["diagnostics"][0]["code"] == "DUPLICATE_ASSET"
    assert duplicate["diagnostics"][0]["path"] == "/assets/1/id"

    document = with_cover(bell())
    document["references"][3]["id"] = "missing-cover"
    missing = report(json.dumps(document))
    assert missing["ok"] is False
    assert "document" not in missing
    assert missing["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert missing["diagnostics"][0]["path"] == "/references/3/id"
    assert "missing-cover" in missing["diagnostics"][0]["message"]
    assert "not imported" in missing["diagnostics"][0]["message"]


def corridor():
    return {
        "id": "bell",
        "title": "Bell",
        "ruleset": "hearth-kit",
        "designer": "Mira Holt",
        "author": "Mira Holt",
        "developer": "Enedi",
        "built_in": True,
        "description": "The hearths are cold.",
        "setup": "Dusk over the square.",
        "starting_location": "square",
        "ending_location": "bridge",
        "locations": [
            {
                "id": "square",
                "name": "The Square",
                "description": "Cold hearthstones.",
                "exits": ["bridge"],
            },
            {
                "id": "bridge",
                "name": "The Bridge",
                "description": "A low stone bridge.",
                "exits": ["square"],
            },
        ],
    }


def scenario_report(text):
    return json.loads(enedi_core.import_scenario(text))


def test_scenario_places_round_trip_credits_and_the_named_start():
    imported = scenario_report(json.dumps(corridor()))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert document["id"] == "bell"
    assert document["title"] == "Bell"
    assert document["ruleset"] == "hearth-kit"
    assert document["designer"] == "Mira Holt"
    assert document["author"] == "Mira Holt"
    assert document["developer"] == "Enedi"
    assert "publisher" not in document
    assert document["built_in"] is True
    assert document["description"] == "The hearths are cold."
    assert document["setup"] == "Dusk over the square."
    assert document["starting_location"] == "square"
    assert document["ending_location"] == "bridge"
    assert document["locations"][0]["id"] == "square"
    assert document["locations"][0]["name"] == "The Square"
    assert document["locations"][0]["exits"] == ["bridge"]
    assert document["locations"][1]["name"] == "The Bridge"
    assert "party" not in document
    assert len(document["locations"]) == 2

    exported_json = json.loads(enedi_core.export_scenario(json.dumps(document), "json"))
    exported_yaml = json.loads(enedi_core.export_scenario(json.dumps(document), "yaml"))
    assert exported_json["ok"] is True
    assert exported_yaml["ok"] is True
    assert scenario_report(exported_json["body"])["document"] == document
    assert scenario_report(exported_yaml["body"])["document"] == document

    compiled = compile_authoring(document)
    assert compiled["plan"] is None
    assert compiled["diagnostics"][0]["code"] == "UNKNOWN_FORMAT"
    assert compiled["diagnostics"][0]["message"] == "missing format; expected authoring_v2"


def test_a_missing_start_or_unreachable_place_is_not_imported():
    missing_title = corridor()
    del missing_title["title"]
    kept_title = scenario_report(json.dumps(missing_title))
    assert kept_title["ok"] is True, kept_title
    assert "title" not in kept_title["document"]
    assert kept_title["document"].get("title") != "Untitled"

    missing_ruleset = corridor()
    del missing_ruleset["ruleset"]
    kept_ruleset = scenario_report(json.dumps(missing_ruleset))
    assert kept_ruleset["ok"] is True, kept_ruleset
    assert "ruleset" not in kept_ruleset["document"]
    assert kept_ruleset["document"].get("ruleset") != "hearth-kit"
    assert kept_ruleset["document"].get("ruleset") != "ember-lite"

    missing_start = corridor()
    del missing_start["starting_location"]
    refused_start = scenario_report(json.dumps(missing_start))
    assert refused_start["ok"] is False
    assert "document" not in refused_start
    assert refused_start["diagnostics"][0]["path"] == "/starting_location"
    assert refused_start["diagnostics"][0]["code"] == "MISSING_FIELD"

    unknown_start = corridor()
    unknown_start["starting_location"] = "hollow"
    refused_unknown = scenario_report(json.dumps(unknown_start))
    assert refused_unknown["ok"] is False
    assert "document" not in refused_unknown
    assert refused_unknown["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert refused_unknown["diagnostics"][0]["path"] == "/starting_location"

    unknown_exit = corridor()
    unknown_exit["locations"][0]["exits"] = ["hollow"]
    refused_exit = scenario_report(json.dumps(unknown_exit))
    assert refused_exit["ok"] is False
    assert "document" not in refused_exit
    assert refused_exit["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert refused_exit["diagnostics"][0]["path"] == "/locations/0/exits/0"

    unreachable = corridor()
    unreachable["locations"].append({"id": "hollow", "name": "The Hollow"})
    refused_far = scenario_report(json.dumps(unreachable))
    assert refused_far["ok"] is False
    assert "document" not in refused_far
    assert refused_far["diagnostics"][0]["code"] == "UNREACHABLE_PLACE"
    assert refused_far["diagnostics"][0]["path"] == "/locations/2"
    assert "The Hollow" in refused_far["diagnostics"][0]["message"]
    assert "The Square" in refused_far["diagnostics"][0]["message"]
    assert "not imported" in refused_far["diagnostics"][0]["message"]

    duplicate = corridor()
    duplicate["locations"][1]["id"] = "square"
    refused_duplicate = scenario_report(json.dumps(duplicate))
    assert refused_duplicate["ok"] is False
    assert "document" not in refused_duplicate
    assert refused_duplicate["diagnostics"][0]["code"] == "DUPLICATE_PLACE"
    assert refused_duplicate["diagnostics"][0]["path"] == "/locations/1/id"

    extra = corridor()
    extra["narration"] = "The mist speaks."
    refused_extra = scenario_report(json.dumps(extra))
    assert refused_extra["ok"] is False
    assert "document" not in refused_extra
    assert refused_extra["diagnostics"][0]["code"] == "UNSUPPORTED_FIELD"
    assert refused_extra["diagnostics"][0]["path"] == "/narration"


def with_features(source):
    document = json.loads(json.dumps(source))
    document["locations"][0]["features"] = [
        {
            "id": "hearth",
            "name": "The Cold Hearth",
            "text": "The stones are cold to the touch.",
            "words": ["hearth", "stones"],
        }
    ]
    document["locations"][1]["features"] = [
        {"id": "span", "name": "The Span", "description": "A low stone bridge."}
    ]
    return document


def test_place_features_round_trip_the_words_the_file_wrote():
    imported = scenario_report(json.dumps(with_features(corridor())))
    assert imported["ok"] is True, imported
    document = imported["document"]
    hearth = document["locations"][0]["features"][0]
    assert hearth["id"] == "hearth"
    assert hearth["name"] == "The Cold Hearth"
    assert hearth["text"] == "The stones are cold to the touch."
    assert hearth["words"] == ["hearth", "stones"]
    assert "description" not in hearth
    span = document["locations"][1]["features"][0]
    assert span["id"] == "span"
    assert span["description"] == "A low stone bridge."
    assert "text" not in span
    assert "words" not in span
    assert document["starting_location"] == "square"
    assert document["designer"] == "Mira Holt"
    assert "party" not in document

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "yaml"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document

    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_a_feature_without_a_name_or_a_duplicate_id_is_not_imported():
    missing_name = with_features(corridor())
    del missing_name["locations"][0]["features"][0]["name"]
    refused_name = scenario_report(json.dumps(missing_name))
    assert refused_name["ok"] is False
    assert "document" not in refused_name
    assert refused_name["diagnostics"][0]["path"] == "/locations/0/features/0/name"
    assert refused_name["diagnostics"][0]["code"] == "MISSING_FIELD"
    assert "not imported" in refused_name["diagnostics"][0]["message"]

    duplicate = with_features(corridor())
    duplicate["locations"][0]["features"].append(
        {"id": "hearth", "name": "Another Hearth"}
    )
    refused_duplicate = scenario_report(json.dumps(duplicate))
    assert refused_duplicate["ok"] is False
    assert "document" not in refused_duplicate
    assert refused_duplicate["diagnostics"][0]["code"] == "DUPLICATE_FEATURE"
    assert refused_duplicate["diagnostics"][0]["path"] == "/locations/0/features/1/id"

    aside = with_features(corridor())
    aside["locations"][0]["features"][0]["aside"] = "The mist speaks."
    refused_aside = scenario_report(json.dumps(aside))
    assert refused_aside["ok"] is False
    assert "document" not in refused_aside
    assert refused_aside["diagnostics"][0]["code"] == "UNSUPPORTED_FIELD"
    assert refused_aside["diagnostics"][0]["path"] == "/locations/0/features/0/aside"


def with_maren(source):
    document = json.loads(json.dumps(source))
    document["npcs"] = [
        {
            "id": "maren",
            "name": "Old Maren",
            "template_id": "maren",
            "personality": "wary, grieving, keeps the old rites",
            "motivations": "wants the fires rekindled",
            "knowledge": ["the hearth-fires are the heart of the village"],
            "relationships": ["keeps the hearth-rites"],
            "location": "square",
            "portrait": "maren.jpg",
        }
    ]
    return document


def test_scenario_people_round_trip_without_filling_a_kit_row():
    imported = scenario_report(json.dumps(with_maren(corridor())))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert len(document["npcs"]) == 1
    maren = document["npcs"][0]
    assert maren["id"] == "maren"
    assert maren["name"] == "Old Maren"
    assert maren["template_id"] == "maren"
    assert maren["personality"] == "wary, grieving, keeps the old rites"
    assert maren["knowledge"] == ["the hearth-fires are the heart of the village"]
    assert maren["relationships"] == ["keeps the hearth-rites"]
    assert maren["location"] == "square"
    assert maren["portrait"] == "maren.jpg"
    assert "hp" not in maren
    assert len(document["locations"]) == 2
    assert document["designer"] == "Mira Holt"
    assert "party" not in document

    only_template = corridor()
    only_template["npcs"] = [
        {"id": "maren", "name": "Old Maren", "template_id": "maren"}
    ]
    kept = scenario_report(json.dumps(only_template))
    assert kept["ok"] is True, kept
    person = kept["document"]["npcs"][0]
    assert person["template_id"] == "maren"
    assert "personality" not in person
    assert "motivations" not in person
    assert len(kept["document"]["npcs"]) == 1

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "json"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document
    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_a_person_without_a_name_or_an_unknown_place_is_not_imported():
    missing_name = with_maren(corridor())
    del missing_name["npcs"][0]["name"]
    kept_name = scenario_report(json.dumps(missing_name))
    assert kept_name["ok"] is True, kept_name
    assert kept_name["document"]["npcs"][0]["id"] == "maren"
    assert "name" not in kept_name["document"]["npcs"][0]

    unknown_place = with_maren(corridor())
    unknown_place["npcs"][0]["location"] = "hollow"
    refused_place = scenario_report(json.dumps(unknown_place))
    assert refused_place["ok"] is False
    assert "document" not in refused_place
    assert refused_place["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert refused_place["diagnostics"][0]["path"] == "/npcs/0/location"

    portrait = with_maren(corridor())
    portrait["npcs"][0]["portrait"] = "../maren.jpg"
    refused_portrait = scenario_report(json.dumps(portrait))
    assert refused_portrait["ok"] is False
    assert "document" not in refused_portrait
    assert refused_portrait["diagnostics"][0]["code"] == "UNSAFE_ASSET"
    assert refused_portrait["diagnostics"][0]["path"] == "/npcs/0/portrait"

    duplicate = with_maren(corridor())
    duplicate["npcs"].append({"id": "maren", "name": "Maren Again"})
    refused_duplicate = scenario_report(json.dumps(duplicate))
    assert refused_duplicate["ok"] is False
    assert "document" not in refused_duplicate
    assert refused_duplicate["diagnostics"][0]["code"] == "DUPLICATE_PERSON"
    assert refused_duplicate["diagnostics"][0]["path"] == "/npcs/1/id"


def with_cold(source):
    document = json.loads(json.dumps(source))
    document["facts"] = [
        {
            "id": "cold-began",
            "kind": "world",
            "text": "The cold began three nights ago.",
            "known_by": ["maren"],
        },
        {
            "id": "guardian-true",
            "kind": "gm_secret",
            "text": "The guardian feeds on the cold.",
        },
    ]
    return document


def test_scenario_facts_round_trip_the_text_and_who_knows_it():
    imported = scenario_report(json.dumps(with_cold(with_maren(corridor()))))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert len(document["facts"]) == 2
    cold = document["facts"][0]
    assert cold["id"] == "cold-began"
    assert cold["kind"] == "world"
    assert cold["text"] == "The cold began three nights ago."
    assert cold["known_by"] == ["maren"]
    secret = document["facts"][1]
    assert secret["id"] == "guardian-true"
    assert secret["kind"] == "gm_secret"
    assert secret["text"] == "The guardian feeds on the cold."
    assert "known_by" not in secret
    assert document["npcs"][0]["name"] == "Old Maren"
    assert "party" not in document

    unkind = with_maren(corridor())
    unkind["facts"] = [
        {"id": "cold-began", "text": "The cold began three nights ago."}
    ]
    kept = scenario_report(json.dumps(unkind))
    assert kept["ok"] is True, kept
    assert "kind" not in kept["document"]["facts"][0]
    assert len(kept["document"]["facts"]) == 1

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "yaml"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document
    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_a_fact_without_its_text_or_an_unknown_person_is_not_imported():
    missing_text = with_cold(with_maren(corridor()))
    del missing_text["facts"][0]["text"]
    refused_text = scenario_report(json.dumps(missing_text))
    assert refused_text["ok"] is False
    assert "document" not in refused_text
    assert refused_text["diagnostics"][0]["path"] == "/facts/0/text"
    assert refused_text["diagnostics"][0]["code"] == "MISSING_FIELD"
    assert "not imported" in refused_text["diagnostics"][0]["message"]

    unknown_person = with_cold(with_maren(corridor()))
    unknown_person["facts"][0]["known_by"] = ["wren"]
    refused_person = scenario_report(json.dumps(unknown_person))
    assert refused_person["ok"] is False
    assert "document" not in refused_person
    assert refused_person["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert refused_person["diagnostics"][0]["path"] == "/facts/0/known_by/0"

    kind = with_cold(with_maren(corridor()))
    kind["facts"][0]["kind"] = "rumour"
    refused_kind = scenario_report(json.dumps(kind))
    assert refused_kind["ok"] is False
    assert "document" not in refused_kind
    assert refused_kind["diagnostics"][0]["code"] == "UNSUPPORTED_FACT"
    assert refused_kind["diagnostics"][0]["path"] == "/facts/0/kind"

    duplicate = with_cold(with_maren(corridor()))
    duplicate["facts"][1]["id"] = "cold-began"
    refused_duplicate = scenario_report(json.dumps(duplicate))
    assert refused_duplicate["ok"] is False
    assert "document" not in refused_duplicate
    assert refused_duplicate["diagnostics"][0]["code"] == "DUPLICATE_FACT"
    assert refused_duplicate["diagnostics"][0]["path"] == "/facts/1/id"


def with_aims(source):
    document = json.loads(json.dumps(source))
    document["objectives"] = [
        {
            "name": "Learn why the fires died",
            "description": "Discover the cause of the cold.",
            "requires_fact": "cold-began",
        },
        {"name": "Reach the Hollow"},
    ]
    return document


def test_scenario_objectives_round_trip_the_name_the_file_gave():
    imported = scenario_report(json.dumps(with_aims(with_cold(with_maren(corridor())))))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert len(document["objectives"]) == 2
    learn = document["objectives"][0]
    assert learn["name"] == "Learn why the fires died"
    assert learn["description"] == "Discover the cause of the cold."
    assert learn["requires_fact"] == "cold-began"
    reach = document["objectives"][1]
    assert reach["name"] == "Reach the Hollow"
    assert "description" not in reach
    assert "requires_fact" not in reach
    assert document["facts"][0]["text"] == "The cold began three nights ago."
    assert "party" not in document

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "json"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document
    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_an_objective_keeps_the_when_the_file_already_wrote(tmp_path):
    from dmcore.scenario import load_scenario

    source = with_aims(with_cold(with_maren(corridor())))
    source["objectives"][0]["when"] = "noticed"
    source["objectives"][1]["when"] = "start"
    imported = scenario_report(json.dumps(source))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert document["objectives"][0]["when"] == "noticed"
    assert document["objectives"][1]["when"] == "start"

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "json"))
    assert exported["ok"] is True, exported
    reloaded = scenario_report(exported["body"])
    assert reloaded["ok"] is True, reloaded
    assert reloaded["document"]["objectives"][0]["when"] == "noticed"
    assert reloaded["document"]["objectives"][1]["when"] == "start"
    assert reloaded["document"] == document

    path = tmp_path / "when-aim.yaml"
    path.write_text(
        "id: bell\n"
        "title: Bell\n"
        "ruleset: hearth-kit\n"
        "starting_location: square\n"
        "locations:\n"
        "  - id: square\n"
        "    name: The Square\n"
        "    exits: []\n"
        "objectives:\n"
        "  - name: Learn why the fires died\n"
        "    when: noticed\n",
        encoding="utf-8",
    )
    loaded = load_scenario(str(path))
    assert loaded.objectives[0]["when"] == "noticed"

    missing = with_aims(with_cold(with_maren(corridor())))
    without = scenario_report(json.dumps(missing))
    assert without["ok"] is True, without
    assert "when" not in without["document"]["objectives"][0]

    missing["objectives"][0]["when"] = 1
    refused = scenario_report(json.dumps(missing))
    assert refused["ok"] is False
    assert "document" not in refused
    assert refused["diagnostics"][0]["code"] == "INVALID_DOCUMENT"
    assert refused["diagnostics"][0]["path"] == "/objectives/0/when"


def test_an_objective_without_a_name_or_an_unknown_fact_is_not_imported():
    missing_name = with_aims(with_cold(with_maren(corridor())))
    del missing_name["objectives"][0]["name"]
    refused_name = scenario_report(json.dumps(missing_name))
    assert refused_name["ok"] is False
    assert "document" not in refused_name
    assert refused_name["diagnostics"][0]["path"] == "/objectives/0/name"
    assert refused_name["diagnostics"][0]["code"] == "MISSING_FIELD"

    unknown_fact = with_aims(with_cold(with_maren(corridor())))
    unknown_fact["objectives"][0]["requires_fact"] = "missing-fact"
    refused_fact = scenario_report(json.dumps(unknown_fact))
    assert refused_fact["ok"] is False
    assert "document" not in refused_fact
    assert refused_fact["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert refused_fact["diagnostics"][0]["path"] == "/objectives/0/requires_fact"

    duplicate = with_aims(with_cold(with_maren(corridor())))
    duplicate["objectives"][1]["name"] = "Learn why the fires died"
    refused_duplicate = scenario_report(json.dumps(duplicate))
    assert refused_duplicate["ok"] is False
    assert "document" not in refused_duplicate
    assert refused_duplicate["diagnostics"][0]["code"] == "DUPLICATE_OBJECTIVE"
    assert refused_duplicate["diagnostics"][0]["path"] == "/objectives/1/name"


def with_ring(source):
    document = json.loads(json.dumps(source))
    document["items"] = [
        {
            "id": "ring",
            "template_id": "ring",
            "name": "Signet Ring of the Hollow",
            "kind": "clue",
            "at": "square",
        },
        {
            "id": "hearth-charm",
            "template_id": "hearth-charm",
            "name": "Hearth Charm",
            "kind": "consumable",
            "effect": {"heal": 3},
        },
    ]
    return document


def test_scenario_items_round_trip_without_filling_an_effect():
    imported = scenario_report(json.dumps(with_ring(corridor())))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert len(document["items"]) == 2
    ring = document["items"][0]
    assert ring["id"] == "ring"
    assert ring["name"] == "Signet Ring of the Hollow"
    assert ring["template_id"] == "ring"
    assert ring["kind"] == "clue"
    assert ring["at"] == "square"
    assert "effect" not in ring
    charm = document["items"][1]
    assert charm["effect"] == {"heal": 3}
    assert "at" not in charm
    assert "party" not in document

    only_template = corridor()
    only_template["items"] = [
        {
            "id": "ring",
            "name": "Signet Ring of the Hollow",
            "template_id": "ring",
        }
    ]
    kept = scenario_report(json.dumps(only_template))
    assert kept["ok"] is True, kept
    item = kept["document"]["items"][0]
    assert item["template_id"] == "ring"
    assert "kind" not in item
    assert "effect" not in item
    assert len(kept["document"]["items"]) == 1

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "yaml"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document
    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_an_item_without_a_name_or_an_unknown_place_is_not_imported():
    missing_name = with_ring(corridor())
    del missing_name["items"][0]["name"]
    kept_name = scenario_report(json.dumps(missing_name))
    assert kept_name["ok"] is True, kept_name
    assert kept_name["document"]["items"][0]["id"] == "ring"
    assert "name" not in kept_name["document"]["items"][0]

    unknown_place = with_ring(corridor())
    unknown_place["items"][0]["at"] = "hollow"
    refused_place = scenario_report(json.dumps(unknown_place))
    assert refused_place["ok"] is False
    assert "document" not in refused_place
    assert refused_place["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert refused_place["diagnostics"][0]["path"] == "/items/0/at"

    duplicate = with_ring(corridor())
    duplicate["items"][1]["id"] = "ring"
    refused_duplicate = scenario_report(json.dumps(duplicate))
    assert refused_duplicate["ok"] is False
    assert "document" not in refused_duplicate
    assert refused_duplicate["diagnostics"][0]["code"] == "DUPLICATE_ITEM"
    assert refused_duplicate["diagnostics"][0]["path"] == "/items/1/id"


def with_lines(source):
    document = json.loads(json.dumps(source))
    document["npcs"] = [
        {
            "id": "halven",
            "name": "Guard Halven",
            "location": "bridge",
            "lines": {
                "ask": "Orders forbid passage past the bridge.",
                "stay": "You tell him to go.",
                "plea_fail": "  ",
                "knife_dc": 12,
            },
        }
    ]
    document["party"] = [{"id": "pc", "name": "Vessa"}]
    return document


def test_dialogue_lines_round_trip_without_authoring_a_missing_line():
    imported = scenario_report(json.dumps(with_lines(corridor())))
    assert imported["ok"] is True, imported
    document = imported["document"]
    lines = document["npcs"][0]["lines"]
    assert lines["ask"] == "Orders forbid passage past the bridge."
    assert lines["stay"] == "You tell him to go."
    assert "plea_fail" not in lines
    assert lines["knife_dc"] == 12
    assert "knife_force" not in lines
    assert len(lines) == 3
    assert "hp" not in document["npcs"][0]
    assert document["party"][0]["id"] == "pc"
    assert "hp" not in document["party"][0]

    only_blank = corridor()
    only_blank["npcs"] = [
        {"id": "halven", "name": "Guard Halven", "lines": {"plea_fail": " "}}
    ]
    kept = scenario_report(json.dumps(only_blank))
    assert kept["ok"] is True, kept
    assert "lines" not in kept["document"]["npcs"][0]

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "yaml"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document
    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_a_line_without_a_name_or_a_list_of_lines_is_not_imported():
    missing_name = with_lines(corridor())
    ask = missing_name["npcs"][0]["lines"].pop("ask")
    missing_name["npcs"][0]["lines"][" "] = ask
    refused_name = scenario_report(json.dumps(missing_name))
    assert refused_name["ok"] is False
    assert "document" not in refused_name
    assert refused_name["diagnostics"][0]["path"] == "/npcs/0/lines"
    assert refused_name["diagnostics"][0]["code"] == "MISSING_FIELD"

    listed = with_lines(corridor())
    listed["npcs"][0]["lines"] = ["Orders forbid passage past the bridge."]
    refused_list = scenario_report(json.dumps(listed))
    assert refused_list["ok"] is False
    assert "document" not in refused_list
    assert refused_list["diagnostics"][0]["code"] == "INVALID_PERSON"
    assert refused_list["diagnostics"][0]["path"] == "/npcs/0/lines"

    duplicate = with_lines(corridor())
    duplicate["npcs"][0]["lines"]["ask "] = "A second ask."
    refused_duplicate = scenario_report(json.dumps(duplicate))
    assert refused_duplicate["ok"] is False
    assert "document" not in refused_duplicate
    assert refused_duplicate["diagnostics"][0]["code"] == "DUPLICATE_LINE"
    assert refused_duplicate["diagnostics"][0]["path"] == "/npcs/0/lines/ask"


def with_hearth_check(source):
    document = json.loads(json.dumps(source))
    document["locations"][0]["features"] = [
        {
            "id": "hearth",
            "name": "The Cold Hearth",
            "text": "The stones are cold to the touch.",
            "check": {"ability": "Might", "dc": 12, "partial": 3, "tag": "force"},
            "sounds": {"fail": "sfx-hearth-fail.mp3", "open": "sfx-hearth-open.mp3"},
        }
    ]
    document["locations"][1]["features"] = [
        {"id": "span", "name": "The Span", "description": "A low stone bridge."}
    ]
    return document


def test_feature_checks_and_sound_names_round_trip_without_inventing_either():
    imported = scenario_report(json.dumps(with_hearth_check(corridor())))
    assert imported["ok"] is True, imported
    document = imported["document"]
    hearth = document["locations"][0]["features"][0]
    assert hearth["check"]["ability"] == "Might"
    assert hearth["check"]["dc"] == 12
    assert hearth["check"]["partial"] == 3
    assert hearth["check"]["tag"] == "force"
    assert hearth["sounds"]["fail"] == "sfx-hearth-fail.mp3"
    assert hearth["sounds"]["open"] == "sfx-hearth-open.mp3"
    assert len(hearth["sounds"]) == 2
    span = document["locations"][1]["features"][0]
    assert "check" not in span
    assert "sounds" not in span
    assert "party" not in document

    ability_only = corridor()
    ability_only["locations"][0]["features"] = [
        {
            "id": "hearth",
            "name": "The Cold Hearth",
            "check": {"ability": "Might"},
            "sounds": {"fail": " "},
        }
    ]
    kept = scenario_report(json.dumps(ability_only))
    assert kept["ok"] is True, kept
    check = kept["document"]["locations"][0]["features"][0]
    assert check["check"]["ability"] == "Might"
    assert "dc" not in check["check"]
    assert "partial" not in check["check"]
    assert "tag" not in check["check"]
    assert "sounds" not in check

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "yaml"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document
    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_a_check_without_an_ability_or_a_sound_path_is_not_imported():
    missing_ability = with_hearth_check(corridor())
    del missing_ability["locations"][0]["features"][0]["check"]["ability"]
    refused_ability = scenario_report(json.dumps(missing_ability))
    assert refused_ability["ok"] is False
    assert "document" not in refused_ability
    assert refused_ability["diagnostics"][0]["path"] == "/locations/0/features/0/check/ability"
    assert refused_ability["diagnostics"][0]["code"] == "MISSING_FIELD"

    unsafe = with_hearth_check(corridor())
    unsafe["locations"][0]["features"][0]["sounds"]["fail"] = "../sfx-hearth-fail.mp3"
    refused_path = scenario_report(json.dumps(unsafe))
    assert refused_path["ok"] is False
    assert "document" not in refused_path
    assert refused_path["diagnostics"][0]["code"] == "UNSAFE_ASSET"
    assert refused_path["diagnostics"][0]["path"] == "/locations/0/features/0/sounds/fail"

    prose = with_hearth_check(corridor())
    prose["locations"][0]["features"][0]["check"]["prose"] = "The lid holds."
    refused_prose = scenario_report(json.dumps(prose))
    assert refused_prose["ok"] is False
    assert "document" not in refused_prose
    assert refused_prose["diagnostics"][0]["code"] == "UNSUPPORTED_FIELD"
    assert refused_prose["diagnostics"][0]["path"] == "/locations/0/features/0/check/prose"


def with_guard(source):
    document = json.loads(json.dumps(source))
    document["encounters"] = [
        {
            "id": "bridge-guard",
            "name": "The Bridge Guard",
            "trigger": "the party tries to pass the bridge",
            "location": "bridge",
            "note": "This is primarily a negotiation.",
            "enemies": [
                {
                    "name": "Guard Halven",
                    "template_id": "guard-halven",
                    "hp": 14,
                    "ac": 13,
                    "to_hit": 1,
                    "damage": "1d6",
                },
                {"name": "Ashward", "template_id": "ashward"},
            ],
            "reward": ["passage to the Hollow"],
        }
    ]
    document["party"] = [{"id": "pc", "name": "Vessa", "hp": 12}]
    return document


def test_scenario_encounters_round_trip_without_filling_hit_points():
    imported = scenario_report(json.dumps(with_guard(corridor())))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert document["party"][0]["id"] == "pc"
    assert document["party"][0]["hp"] == 12
    encounter = document["encounters"][0]
    assert encounter["id"] == "bridge-guard"
    assert encounter["name"] == "The Bridge Guard"
    assert encounter["trigger"] == "the party tries to pass the bridge"
    assert encounter["location"] == "bridge"
    assert encounter["note"] == "This is primarily a negotiation."
    assert encounter["reward"] == ["passage to the Hollow"]
    halven = encounter["enemies"][0]
    assert halven["name"] == "Guard Halven"
    assert halven["template_id"] == "guard-halven"
    assert halven["hp"] == 14
    assert halven["ac"] == 13
    assert halven["to_hit"] == 1
    assert halven["damage"] == "1d6"
    ashward = encounter["enemies"][1]
    assert ashward["name"] == "Ashward"
    assert ashward["template_id"] == "ashward"
    assert "hp" not in ashward
    assert "ac" not in ashward
    assert "damage" not in ashward

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "yaml"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document
    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_an_encounter_without_a_name_or_an_unknown_place_is_not_imported():
    missing_name = with_guard(corridor())
    del missing_name["encounters"][0]["name"]
    kept_name = scenario_report(json.dumps(missing_name))
    assert kept_name["ok"] is True, kept_name
    assert kept_name["document"]["encounters"][0]["id"] == missing_name["encounters"][0]["id"]
    assert "name" not in kept_name["document"]["encounters"][0]

    unknown_place = with_guard(corridor())
    unknown_place["encounters"][0]["location"] = "hollow"
    refused_place = scenario_report(json.dumps(unknown_place))
    assert refused_place["ok"] is False
    assert "document" not in refused_place
    assert refused_place["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert refused_place["diagnostics"][0]["path"] == "/encounters/0/location"

    attacks = with_guard(corridor())
    attacks["encounters"][0]["enemies"][0]["attacks"] = [
        {"id": "strike", "name": "Strike"}
    ]
    kept_attacks = scenario_report(json.dumps(attacks))
    assert kept_attacks["ok"] is True, kept_attacks
    assert kept_attacks["document"]["encounters"][0]["enemies"][0]["attacks"][0]["id"] == "strike"

    loot = with_guard(corridor())
    loot["encounters"][0]["enemies"][0]["loot"] = "a ring"
    refused_loot = scenario_report(json.dumps(loot))
    assert refused_loot["ok"] is False
    assert "document" not in refused_loot
    assert refused_loot["diagnostics"][0]["code"] == "UNSUPPORTED_FIELD"
    assert refused_loot["diagnostics"][0]["path"] == "/encounters/0/enemies/0/loot"


def with_journal(source):
    document = json.loads(json.dumps(source))
    document["locations"][0]["features"] = [
        {"id": "hearth", "name": "The Cold Hearth"}
    ]
    document["items"] = [{"id": "ring", "name": "Signet Ring of the Hollow"}]
    document["journal"] = [
        {
            "id": "cold-night",
            "title": "The Cold Night",
            "text": "The hearths have gone cold.",
            "unlock": {"on": "start"},
        },
        {"id": "blank-page", "title": "Unwritten", "text": " "},
        {
            "id": "hearth-note",
            "text": "The stones remember the fire.",
            "unlock": {"on": "examine", "feature": "hearth"},
            "expands": "cold-night",
        },
        {
            "id": "guard-seen",
            "text": "Halven stands on the bridge.",
            "unlock": {"on": "see_enemy", "enemy": "bridge-guard", "stage": 1},
        },
    ]
    return document


def test_journal_entries_round_trip_without_authoring_a_missing_line():
    imported = scenario_report(json.dumps(with_journal(with_guard(corridor()))))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert document["party"][0]["id"] == "pc"
    assert len(document["journal"]) == 3
    assert document["journal"][0]["id"] == "cold-night"
    assert document["journal"][0]["title"] == "The Cold Night"
    assert document["journal"][0]["text"] == "The hearths have gone cold."
    assert document["journal"][0]["unlock"]["on"] == "start"
    assert "feature" not in document["journal"][0]["unlock"]
    assert "blank-page" not in [entry["id"] for entry in document["journal"]]
    assert document["journal"][1]["expands"] == "cold-night"
    assert document["journal"][1]["unlock"]["feature"] == "hearth"
    assert "title" not in document["journal"][1]
    assert document["journal"][2]["unlock"]["enemy"] == "bridge-guard"
    assert document["journal"][2]["unlock"]["stage"] == 1

    exported = json.loads(enedi_core.export_scenario(json.dumps(document), "json"))
    assert exported["ok"] is True, exported
    assert scenario_report(exported["body"])["document"] == document
    compiled = compile_authoring(document)
    assert compiled["plan"] is None


def test_a_journal_entry_without_an_id_or_an_unknown_feature_is_not_imported():
    missing_id = with_journal(with_guard(corridor()))
    del missing_id["journal"][0]["id"]
    refused_id = scenario_report(json.dumps(missing_id))
    assert refused_id["ok"] is False
    assert "document" not in refused_id
    assert refused_id["diagnostics"][0]["path"] == "/journal/0/id"
    assert refused_id["diagnostics"][0]["code"] == "MISSING_FIELD"

    unknown_feature = with_journal(with_guard(corridor()))
    unknown_feature["journal"][2]["unlock"]["feature"] = "span"
    refused_feature = scenario_report(json.dumps(unknown_feature))
    assert refused_feature["ok"] is False
    assert "document" not in refused_feature
    assert refused_feature["diagnostics"][0]["code"] == "UNKNOWN_REFERENCE"
    assert refused_feature["diagnostics"][0]["path"] == "/journal/1/unlock/feature"

    sibling = corridor()
    sibling["journal_file"] = "hearth_journal.yaml"
    kept_file = scenario_report(json.dumps(sibling))
    assert kept_file["ok"] is True, kept_file
    assert kept_file["document"]["journal_file"] == "hearth_journal.yaml"
    assert "journal" not in kept_file["document"]

    escaped = corridor()
    escaped["journal_file"] = "../secret.yaml"
    refused_file = scenario_report(json.dumps(escaped))
    assert refused_file["ok"] is False
    assert "document" not in refused_file
    assert refused_file["diagnostics"][0]["code"] == "UNSUPPORTED_ASSET"
    assert refused_file["diagnostics"][0]["path"] == "/journal_file"

    drive = corridor()
    drive["journal_file"] = "C:notes.yaml"
    refused_drive = scenario_report(json.dumps(drive))
    assert refused_drive["ok"] is False
    assert "document" not in refused_drive
    assert refused_drive["diagnostics"][0]["code"] == "UNSUPPORTED_ASSET"
    assert refused_drive["diagnostics"][0]["path"] == "/journal_file"


def test_the_host_imports_a_scenario_the_rust_reader_accepts(tmp_path):
    from dmcore.content_import import export_scenario, import_path, import_scenario

    path = tmp_path / "bell.yaml"
    path.write_text(json.dumps(corridor()), encoding="utf-8")
    report = import_path(str(path))
    assert report["ok"] is True, report
    assert report["document"]["id"] == "bell"
    assert report["document"]["starting_location"] == "square"
    again = import_scenario(export_scenario(report["document"], "yaml")["body"])
    assert again["document"] == report["document"]


def test_the_host_refuses_an_unknown_saved_format_and_imports_nothing(tmp_path):
    from dmcore.content_import import import_path

    path = tmp_path / "bell.yaml"
    path.write_text("format: pack_v0\nid: bell\n", encoding="utf-8")
    report = import_path(str(path))
    assert report["ok"] is False
    assert "document" not in report
    assert report["diagnostics"][0]["code"] == "UNKNOWN_FORMAT"


def test_the_supported_loader_opens_every_catalog_scenario_through_rust():
    from dmcore.content_import import import_path
    from dmcore.scenario import load_scenario

    folder = os.path.join(os.path.dirname(__file__), "..", "scenarios")
    opened = []
    for name in sorted(os.listdir(folder)):
        if not name.endswith(".yaml") or name.endswith("_journal.yaml"):
            continue
        path = os.path.join(folder, name)
        report = import_path(path)
        assert report["ok"] is True, (name, report)
        loaded = load_scenario(path)
        assert loaded.id == report["document"]["id"]
        opened.append(name)
    assert "nightmare_dicebound.yaml" in opened
    assert "signal_accord.yaml" in opened
    assert "army-of-the-damned.yaml" in opened


def test_the_supported_loader_opens_the_catalog_scenario_through_rust():
    from dmcore.content_import import import_path
    from dmcore.scenario import load_scenario

    path = os.path.join(os.path.dirname(__file__), "..", "scenarios", "nightmare_dicebound.yaml")
    report = import_path(path)
    assert report["ok"] is True, report
    document = report["document"]
    assert document["id"] == "minster-requiem"
    assert document["art"] == "nightmare_dicebound.yaml|cover.png"
    assert document["journal_file"] == "minster_journal.yaml"
    assert document["party"][0]["id"] == "pc"
    assert document["party"][0]["hp"] == 15
    assert document["npcs"][0]["name"] == "The Skiffman"
    assert document["play"]["topics"], "the adventure lost what its people talk about"
    assert len(document["journal"]) > 1
    loaded = load_scenario(path)
    assert loaded.id == "minster-requiem"
    assert loaded.raw["art"] == document["art"]
    assert loaded.party[0]["hp"] == 15
    assert any(entry.get("id") == document["journal"][0]["id"] for entry in loaded.journal)


def test_play_keeps_doors_pools_and_a_sound_gain_the_file_already_wrote():
    source = corridor()
    del source["title"]
    del source["locations"][0]["name"]
    source["locations"][0]["doors"] = [
        {"to": "bridge", "locked": True, "opens_with": "ring"}
    ]
    source["locations"][0]["features"] = [
        {
            "id": "hearth",
            "name": "The Cold Hearth",
            "pool": ["ring"],
            "sounds": {
                "fail": "sfx-hearth-fail.mp3",
                "open": {"file": "sfx-hearth-open.mp3", "gain": 0.8},
            },
        }
    ]
    source["npcs"] = [{"id": "guide", "location": "square", "hp": 0, "hidden": True}]
    source["items"] = [{"id": "ring", "location": "square"}]
    source["encounters"] = [
        {
            "id": "trial",
            "location": "square",
            "enemies": [{"id": "foe", "name": "Foe", "hp": 3}],
        }
    ]
    imported = scenario_report(json.dumps(source))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert "title" not in document
    assert document.get("title") != "Untitled"
    assert "name" not in document["locations"][0]
    assert document["locations"][0]["doors"][0]["opens_with"] == "ring"
    assert document["locations"][0]["features"][0]["pool"] == ["ring"]
    assert document["locations"][0]["features"][0]["sounds"]["open"]["file"] == "sfx-hearth-open.mp3"
    assert document["locations"][0]["features"][0]["sounds"]["open"]["gain"] == 0.8
    assert "name" not in document["npcs"][0]
    assert document["npcs"][0]["hp"] == 0
    assert document["npcs"][0]["hidden"] is True
    assert "name" not in document["items"][0]
    assert document["items"][0]["location"] == "square"
    assert "name" not in document["encounters"][0]


def test_malformed_yaml_returns_a_rust_diagnostic(tmp_path):
    from dmcore.content_import import import_path

    path = tmp_path / "invalid.yaml"
    path.write_text("format: [", encoding="utf-8")
    report = import_path(str(path))
    assert not report["ok"]
    assert report["diagnostics"][0]["code"] == "UNREADABLE"
    assert not report.get("document")


def kit_only_ember():
    return {
        "id": "kit-only",
        "ruleset": "ember-lite",
        "designer": "Mira Holt",
        "author": "Mira Holt",
        "developer": "Enedi",
        "starting_location": "square",
        "locations": [{"id": "square", "name": "The Square", "exits": []}],
        "npcs": [{"id": "maren", "template_id": "maren", "location": "square"}],
        "items": [{"id": "ring", "template_id": "ring", "at": "square"}],
        "encounters": [
            {
                "id": "guardian",
                "name": "The Guardian",
                "location": "square",
                "enemies": [
                    {"id": "ashward", "name": "Ashward", "template_id": "ashward"}
                ],
            }
        ],
    }


def test_from_dict_keeps_imported_rows_without_filling_kit_or_inventing_names():
    from dmcore.scenario import Scenario

    source = kit_only_ember()
    imported = scenario_report(json.dumps(source))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert document["designer"] == "Mira Holt"
    assert "title" not in document
    assert document["npcs"][0]["template_id"] == "maren"
    assert "name" not in document["npcs"][0]
    assert "personality" not in document["npcs"][0]
    assert document["items"][0]["template_id"] == "ring"
    assert "name" not in document["items"][0]
    assert "kind" not in document["items"][0]
    assert document["encounters"][0]["enemies"][0]["template_id"] == "ashward"
    assert document["encounters"][0]["enemies"][0]["name"] == "Ashward"
    assert "hp" not in document["encounters"][0]["enemies"][0]

    loaded = Scenario.from_dict(document)
    assert loaded.title == ""
    assert loaded.title != "Untitled"
    assert loaded.ruleset == "ember-lite"
    assert loaded.raw["designer"] == "Mira Holt"
    assert loaded.npcs["maren"].name == ""
    assert loaded.npcs["maren"].name != "maren"
    assert loaded.npcs["maren"].personality == ""
    assert "personality" not in loaded.raw["npcs"][0]
    assert loaded.items["ring"].name == ""
    assert loaded.items["ring"].kind == ""
    assert loaded.items["ring"].kind != "generic"
    assert "kind" not in loaded.raw["items"][0]
    enemy = loaded.encounters["guardian"].enemies[0]
    assert enemy.get("name") == "Ashward"
    assert "hp" not in enemy
    assert "ac" not in enemy
    assert loaded.raw["items"][0]["template_id"] == "ring"
    assert loaded.raw == document

    issues = loaded.validate()
    assert any("missing 'hp'" in issue for issue in issues), issues
    assert any("Ashward" in issue or "The Guardian" in issue for issue in issues), issues

    exported = json.loads(enedi_core.export_scenario(json.dumps(loaded.raw), "json"))
    assert exported["ok"] is True, exported
    again = scenario_report(exported["body"])
    assert again["ok"] is True, again
    assert again["document"] == document
    assert again["document"]["designer"] == "Mira Holt"


def test_from_dict_does_not_replace_a_missing_ruleset_with_ember_lite():
    from dmcore.scenario import Scenario

    source = corridor()
    del source["title"]
    del source["ruleset"]
    imported = scenario_report(json.dumps(source))
    assert imported["ok"] is True, imported
    document = imported["document"]
    assert "title" not in document
    assert "ruleset" not in document

    loaded = Scenario.from_dict(document)
    assert loaded.title == ""
    assert loaded.ruleset == ""
    assert loaded.ruleset != "ember-lite"
    issues = loaded.validate()
    assert any("ruleset" in issue and "not supported" in issue for issue in issues), issues
    assert loaded.raw.get("title") is None
    assert "ruleset" not in loaded.raw


def test_load_scenario_keeps_the_imported_document_without_kit_fill(tmp_path):
    from dmcore.content_import import import_path
    from dmcore.scenario import load_scenario

    path = tmp_path / "kit-only.yaml"
    path.write_text(json.dumps(kit_only_ember()), encoding="utf-8")
    report = import_path(str(path))
    assert report["ok"] is True, report
    loaded = load_scenario(str(path))
    assert loaded.raw == report["document"]
    assert loaded.title == ""
    assert loaded.npcs["maren"].name == ""
    assert loaded.items["ring"].kind == ""
    assert "hp" not in loaded.encounters["guardian"].enemies[0]
    assert loaded.raw["author"] == "Mira Holt"

    hollow = os.path.join(os.path.dirname(__file__), "..", "scenarios", "ember_hollow.yaml")
    catalog = import_path(hollow)
    assert catalog["ok"] is True, catalog
    played = load_scenario(hollow)
    assert played.title == "Ember Hollow"
    assert played.ruleset == "ember-lite"
    assert played.items["ring"].name == "Signet Ring of the Hollow"
    assert played.raw["items"][0]["name"] == catalog["document"]["items"][0]["name"]
    campaign = played.build_campaign("hollow")
    assert campaign.entities["pc"].hp == 12
    assert "enemy-Ashward" in campaign.entities


def test_an_unsupported_import_still_names_the_repair(tmp_path):
    from dmcore.scenario import load_scenario

    path = tmp_path / "broken.yaml"
    path.write_text(
        json.dumps(
            {
                "id": "bell",
                "title": "Bell",
                "ruleset": "hearth-kit",
                "starting_location": "square",
                "locations": [
                    {"id": "square", "name": "The Square", "exits": ["hollow"]},
                ],
            }
        ),
        encoding="utf-8",
    )
    try:
        load_scenario(str(path))
    except ValueError as exc:
        message = str(exc)
    else:
        raise AssertionError("an exit to an unknown place was imported")
    assert "was not imported" in message
    assert "/locations/0/exits/0" in message or "hollow" in message


def test_a_name_that_python_reads_as_a_boolean_or_a_number_stays_a_name():
    import yaml

    document = {
        "id": "bell",
        "title": "No",
        "ruleset": "hearth-kit",
        "starting_location": "on",
        "locations": [
            {"id": "on", "name": "12:30", "exits": ["off"]},
            {"id": "off", "name": "2026-12-28", "exits": ["on"]},
        ],
    }
    sent = json.loads(enedi_core.export_scenario(json.dumps(document), "yaml"))
    assert sent["ok"] is True, sent
    held = yaml.safe_load(sent["body"])
    assert held["title"] == "No"
    assert held["starting_location"] == "on"
    assert [row["name"] for row in held["locations"]] == ["12:30", "2026-12-28"]
    assert held["locations"][0]["exits"] == ["off"]
