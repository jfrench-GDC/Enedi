"""Saved content import: an unknown format is refused, authoring_v2 round-trips.

Credits and stable references stay on the imported document. The compiler
still receives the ruleset without those pipeline fields, and the played
seats are the seats the file named.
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
