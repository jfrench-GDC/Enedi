"""Run explicitly against a built wheel. A missing extension must fail this job."""
import json
from pathlib import Path

import enedi_core
from jsonschema import Draft202012Validator

from dmcore.contract import digest_of
from dmcore.core_bridge import compile_authoring, rust_available

HERE = Path(__file__).parent
SCHEMA = json.loads(enedi_core.authoring_schema())
VALIDATOR = Draft202012Validator(SCHEMA)


def document():
    return json.loads((HERE / "harbour.json").read_text(encoding="utf-8"))


def schema_fields(node):
    if isinstance(node, dict):
        for member in node.get("properties", {}).values():
            assert member["x-enedi-role"] in {"executable", "presentation"}
            yield id(member)
        for child in node.values():
            yield from schema_fields(child)
    elif isinstance(node, list):
        for child in node:
            yield from schema_fields(child)


def instance_fields(node, data):
    if "$ref" in node:
        yield from instance_fields(SCHEMA["$defs"][node["$ref"].split("/")[-1]], data)
    for choice in node.get("oneOf", []) + node.get("anyOf", []):
        if VALIDATOR.evolve(schema=choice).is_valid(data):
            yield from instance_fields(choice, data)
    if isinstance(data, list) and "items" in node:
        for item in data:
            yield from instance_fields(node["items"], item)
    if isinstance(data, dict):
        for key, member in node.get("properties", {}).items():
            if key in data:
                yield id(member)
                yield from instance_fields(member, data[key])


def test_schema_round_trip_and_all_fields_exercised():
    Draft202012Validator.check_schema(SCHEMA)
    assert SCHEMA == json.loads((HERE.parent / "ruleset.schema.json").read_text(encoding="utf-8"))
    original = document()
    VALIDATOR.validate(original)
    assert set(schema_fields(SCHEMA)) == set(instance_fields(SCHEMA, original))
    first = json.loads(enedi_core.round_trip(json.dumps(original)))
    second = json.loads(enedi_core.round_trip(json.dumps(first, sort_keys=True)))
    assert original == first == second
    report = compile_authoring(first)
    assert report["diagnostics"] == []
    assert report["plan"]["rules"] == original["rules"]
    assert report["digest"] == digest_of(report["plan"])


def test_presentation_mutations_leave_the_rules_alone():
    baseline = compile_authoring(document())
    edits = {"title": "New title", "labels": {}, "advice": [], "panels": []}
    assert set(edits) == set(SCHEMA["$defs"]["Presentation"]["properties"])
    for key, replacement in edits.items():
        changed = document()
        changed["presentation"][key] = replacement
        result = compile_authoring(changed)
        assert result["digest"] == baseline["digest"], key
    changed = document()
    changed["rules"]["values"][0]["initial"]["number"] = 2
    assert compile_authoring(changed)["digest"] != baseline["digest"]


def test_compiler_does_not_enable_execution():
    """A failed compile still yields no plan. Campaign play is start and resume."""
    assert rust_available()
    broken = document()
    broken["rules"]["templates"][0]["abilities"][0]["costs"][0]["account"] = "oil"
    report = compile_authoring(broken)
    assert report["plan"] is None
    assert report["diagnostics"][0]["path"] == "/rules/templates/0/abilities/0/costs/0/account"
    assert report["actions"] == {}


def leaves(data, path=()):
    if isinstance(data, dict):
        for k, v in data.items():
            yield from leaves(v, path + (k,))
    elif isinstance(data, list):
        for i, v in enumerate(data):
            yield from leaves(v, path + (i,))
    else:
        yield path, data


def test_each_fixture_leaf_is_preserved_or_rejected_never_silently_dropped():
    """This checks the compiled plan boundary. Play still needs executor tests."""
    baseline = compile_authoring(document())
    accepted = set()
    for path, value in leaves(document()):
        changed = document()
        obj = changed
        for key in path[:-1]:
            obj = obj[key]
        if isinstance(value, bool):
            replacement = not value
        elif isinstance(value, int):
            replacement = value + 1
        else:
            replacement = value + "_changed"
        obj[path[-1]] = replacement
        if not VALIDATOR.is_valid(changed):
            continue
        assert json.loads(enedi_core.round_trip(json.dumps(changed))) == changed, path
        result = compile_authoring(changed)
        if result["diagnostics"]:
            assert result["plan"] is None and not result["actions"], path
            continue
        accepted.add(path[0])
        assert result["plan"]["rules"] == changed["rules"], path
        assert (result["digest"] == baseline["digest"]) == (path[0] == "presentation"), path
    assert accepted == {"rules", "presentation"}
