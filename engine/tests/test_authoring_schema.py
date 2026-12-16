"""One canonical authoring format, checked against the installed Rust core."""
import json

import pytest

from dmcore.core_bridge import AUTHORING_FORMAT, compile_authoring

enedi_core = pytest.importorskip("enedi_core")


def schema():
    return json.loads(enedi_core.authoring_schema())


def format_values(document):
    """Enum or const values published for the document format."""
    nodes = [document["properties"]["format"]]
    ref = nodes[0].get("$ref")
    if ref:
        nodes.append(document["$defs"][ref.rsplit("/", 1)[-1]])
    values = []
    for node in nodes:
        if "enum" in node:
            values.extend(node["enum"])
        if "const" in node:
            values.append(node["const"])
    return values


def empty_value(node):
    kind = node.get("type")
    if kind == "array":
        return []
    if kind == "object":
        return {}
    if kind == "string":
        return ""
    raise AssertionError(f"unsupported schema type {kind}")


def minimal(fmt=AUTHORING_FORMAT, *, include_format=True):
    document = schema()
    rules_def = document["$defs"]["Rules"]
    presentation_def = document["$defs"]["Presentation"]
    body = {
        "rules": {
            name: empty_value(rules_def["properties"][name])
            for name in rules_def["required"]
        },
        "presentation": {
            name: empty_value(presentation_def["properties"][name])
            for name in presentation_def["required"]
        },
    }
    if include_format:
        body["format"] = fmt
    return body


def test_schema_format_is_only_authoring_v2():
    assert enedi_core.AUTHORING_FORMAT == AUTHORING_FORMAT == "authoring_v2"
    assert format_values(schema()) == [AUTHORING_FORMAT]


def test_presentation_and_rules_are_marked():
    document = schema()
    assert document["properties"]["presentation"]["x-enedi-role"] == "presentation"
    presentation = document["$defs"]["Presentation"]["properties"]
    assert presentation
    for name, prop in presentation.items():
        assert prop["x-enedi-role"] == "presentation", name
    rules = document["$defs"]["Rules"]["properties"]
    assert rules
    for name, prop in rules.items():
        assert prop["x-enedi-role"] == "executable", name
    assert document["properties"]["rules"]["x-enedi-role"] == "executable"


def test_minimal_authoring_v2_compiles():
    report = compile_authoring(minimal())
    assert report["diagnostics"] == []
    assert report["plan"]["format"] == AUTHORING_FORMAT


def format_diagnostic(report):
    assert report["plan"] is None
    diagnostics = report["diagnostics"]
    assert len(diagnostics) == 1
    diagnostic = diagnostics[0]
    assert set(diagnostic) == {"path", "code", "message"}
    assert diagnostic["path"] == "/format"
    assert diagnostic["code"] == "UNKNOWN_FORMAT"
    return diagnostic


def test_unknown_and_missing_format_are_rejected():
    unknown = format_diagnostic(compile_authoring(minimal("authoring_v1")))
    missing = format_diagnostic(compile_authoring(minimal(include_format=False)))
    assert unknown["message"] == 'unknown format "authoring_v1"; expected authoring_v2'
    assert missing["message"] == "missing format; expected authoring_v2"
