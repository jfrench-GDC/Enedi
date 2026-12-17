"""Saved content import: an unknown format is refused, authoring_v2 round-trips.

Credits, stable references, and asset file names stay on the imported document.
The compiler still receives the ruleset without those pipeline fields, and the
played seats are the seats the file named. An asset path that leaves the file
is refused and nothing is imported.
"""
import json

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
