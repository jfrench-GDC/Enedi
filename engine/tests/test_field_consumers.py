"""Every executable rules collection has a compiler consumer.

Skipped unless the Rust core is built. A legal row must show up in the index or
in a diagnostic. Presentation edits must leave the plan digest alone.
"""

import json
import unittest

from dmcore.core_bridge import compile_authoring, rust_available


def _schema():
    import enedi_core

    return json.loads(enedi_core.authoring_schema())


def _mentions(report, collection):
    needle = f"/rules/{collection}/"
    paths = list(report["index"].values())
    paths.extend(item["path"] for item in report["diagnostics"])
    return any(needle in path for path in paths)


def _step_ops(schema):
    return [arm["properties"]["op"]["const"] for arm in schema["$defs"]["Step"]["oneOf"]]


def ruleset():
    """One legal row in every rules collection, and one of each procedure step."""
    seat = "hero.seat.player"
    procedure = "hero.procedure.act"
    die = "hero.die.coin"
    stamina = "hero.resource.stamina"
    harm = "hero.track.harm"
    might = "hero.field.might"
    place = "hero.place.square"
    steps = [
        {
            "op": "check",
            "die": die,
            "against": {"literal": 1},
            "capture": "toss",
            "output": "hit",
        },
        {
            "op": "when",
            "output": "hit",
            "pass": [{"op": "apply", "condition": "hero.condition.hurt"}],
            "fail": [],
        },
        {
            "op": "choice",
            "seat": seat,
            "prompt": "Go on?",
            "options": [
                {
                    "id": "yes",
                    "label": "Yes",
                    "effects": [{"op": "adjust", "account": stamina, "delta": {"literal": -1}}],
                },
                {"id": "no", "label": "No", "effects": []},
            ],
        },
        {"op": "pay", "cost": {"account": stamina, "amount": {"literal": 1}}},
        {"op": "effect", "effect": {"op": "adjust", "account": harm, "delta": {"literal": 1}}},
        {"op": "roll", "die": die},
        {"op": "sum", "die": die, "capture": "rolled"},
        {"op": "add", "capture": "rolled", "right": {"literal": 1}, "output": "total"},
        {"op": "margin", "left": "total", "right": {"literal": 1}, "capture": "gap"},
        {"op": "pass", "margin": "gap", "output": "cleared"},
        {"op": "remember", "amount": {"literal": 1}, "output": "kept"},
        {"op": "travel", "connection": "hero.connection.road"},
        {"op": "tick", "clock": "hero.clock.watch", "amount": {"literal": 1}},
        {"op": "lookup", "table": "hero.table.odds", "input": {"literal": 1}},
        {
            "op": "invoke",
            "ability": "hero.template.blade.ability.swing",
            "window": "action",
            "optional": True,
        },
        {
            "op": "compare",
            "left": {"read": might},
            "right": {"literal": 1},
            "pass": [],
            "fail": [],
        },
        {
            "op": "diff",
            "name": "gap_now",
            "left": {"read": might},
            "right": {"literal": 1},
        },
        {
            "op": "hold",
            "name": "ahead",
            "kind": "boolean",
            "value": {"calc": "gt", "of": [{"ref": "gap_now"}, {"lit": 0}]},
        },
        {
            "op": "when_calc",
            "when": {"all": [{"calc": "gte", "of": [{"ref": "gap_now"}, {"lit": 0}]}]},
            "pass": [],
            "fail": [],
        },
    ]
    return {
        "format": "authoring_v2",
        "rules": {
            "owners": [{"id": "hero", "scope": "character"}],
            "fields": [{"id": "might", "owner": "hero", "initial": {"number": 2}}],
            "facts": [{"id": "mark", "owner": "hero"}],
            "tracks": [{"id": "harm", "owner": "hero", "min": 0, "max": 4, "initial": 0}],
            "resources": [{"id": "stamina", "owner": "hero", "min": 0, "max": 4, "initial": 3}],
            "dice": [{
                "id": "coin",
                "owner": "hero",
                "faces": [{"value": {"number": 1}, "weight": 1}],
            }],
            "zones": [{"id": "pack", "owner": "hero", "visibility": "owner", "capacity": 1}],
            "cards": [{"id": "lantern", "owner": "hero", "label": "Lantern", "icons": {"scroll": 1}}],
            "decks": [{
                "id": "pack",
                "owner": "hero",
                "zone": "hero.zone.pack",
                "cards": ["hero.template.blade"],
            }],
            "object_types": [{"id": "weapon", "owner": "hero", "fields": [might]}],
            "templates": [{
                "id": "blade",
                "owner": "hero",
                "object_type": "hero.type.weapon",
                "abilities": [{
                    "id": "swing",
                    "window": "action",
                    "costs": [{"account": stamina, "amount": {"literal": 1}}],
                    "effects": [{"op": "adjust", "account": harm, "delta": {"literal": 1}}],
                }],
            }],
            "places": [{
                "id": "square",
                "owner": "hero",
                "on_enter": [{"op": "adjust", "account": harm, "delta": {"literal": 1}}],
            }],
            "connections": [{
                "id": "road",
                "owner": "hero",
                "from": place,
                "to": place,
                "costs": [],
            }],
            "climates": [{
                "id": "wind",
                "owner": "hero",
                "modifiers": [{"target": might, "delta": {"literal": 1}}],
            }],
            "conditions": [{
                "id": "hurt",
                "owner": "hero",
                "modifiers": [{"target": might, "delta": {"literal": -1}}],
                "turns": 1,
            }],
            "clocks": [{
                "id": "watch",
                "owner": "hero",
                "segments": 2,
                "complete": [{"op": "apply", "condition": "hero.condition.hurt"}],
            }],
            "tables": [{
                "id": "odds",
                "owner": "hero",
                "min": 1,
                "max": 1,
                "rows": [{"low": 1, "high": 1, "result": {"text": "even"}}],
            }],
            "values": [{"id": "bonus", "owner": "hero", "initial": {"number": 1}}],
            "procedures": [{
                "id": "act",
                "owner": "hero",
                "access": "player",
                "automation_level": "automated",
                "costs": [{"account": stamina, "amount": {"literal": 1}}],
                "available": {
                    "kind": "compare",
                    "op": "gte",
                    "left": {"read": stamina},
                    "right": {"literal": 0},
                },
                "steps": steps,
            }],
            "actions": [{
                "id": "act",
                "owner": "hero",
                "procedure": procedure,
                "seat": seat,
            }],
            "seats": [{"id": "player", "owner": "hero", "role": "player"}],
            "book_entries": [{"chapter": "play", "id": "act"}],
            "book_links": [{"procedure": procedure, "chapter": "play", "entry": "act"}],
        },
        "presentation": {
            "title": "Field proof",
            "labels": {stamina: "Stamina"},
            "advice": ["Spend stamina carefully."],
            "panels": [{"seat": seat, "bindings": ["hero.action.act", stamina]}],
        },
    }


@unittest.skipUnless(rust_available(), "the Rust core is not built")
class FieldConsumerTests(unittest.TestCase):
    def test_every_collection_and_step_is_consumed(self):
        schema = _schema()
        self.assertEqual(schema["properties"]["rules"]["x-enedi-role"], "executable")
        self.assertEqual(schema["properties"]["presentation"]["x-enedi-role"], "presentation")
        for name, prop in schema["$defs"]["Rules"]["properties"].items():
            self.assertEqual(prop["x-enedi-role"], "executable", name)
        for name, prop in schema["$defs"]["Presentation"]["properties"].items():
            self.assertEqual(prop["x-enedi-role"], "presentation", name)

        document = ruleset()
        collections = list(schema["$defs"]["Rules"]["properties"])
        self.assertEqual(set(document["rules"]), set(collections))
        for name in collections:
            self.assertEqual(len(document["rules"][name]), 1, name)
        ops = [step["op"] for step in document["rules"]["procedures"][0]["steps"]]
        self.assertEqual(set(ops), set(_step_ops(schema)))
        self.assertLess(ops.index("check"), ops.index("when"))

        report = compile_authoring(document)
        self.assertEqual(report["diagnostics"], [])
        self.assertTrue(report["digest"])
        self.assertEqual(set(report["plan"]), {"format", "rules"})
        self.assertEqual(report["plan"]["rules"], document["rules"])
        self.assertEqual(
            [step["op"] for step in report["plan"]["rules"]["procedures"][0]["steps"]],
            ops,
        )
        for name in collections:
            self.assertTrue(_mentions(report, name), name)

    def test_presentation_edits_keep_the_digest(self):
        baseline = compile_authoring(ruleset())
        self.assertTrue(baseline["digest"])
        edits = {
            "title": "A different title",
            "labels": {"hero.field.might": "Might"},
            "advice": ["A different note."],
        }
        presentation = set(_schema()["$defs"]["Presentation"]["properties"])
        self.assertTrue(set(edits) <= presentation)
        for key, value in edits.items():
            changed = ruleset()
            changed["presentation"][key] = value
            result = compile_authoring(changed)
            self.assertEqual(result["diagnostics"], [])
            self.assertEqual(result["digest"], baseline["digest"], key)
            self.assertEqual(result["index"], baseline["index"], key)

    def test_executable_edits_change_the_compiler_record(self):
        """A digest or index change is compiler evidence. It does not close P1A-12."""
        baseline = compile_authoring(ruleset())
        self.assertTrue(baseline["digest"])

        changed = ruleset()
        changed["rules"]["resources"][0]["initial"] = 2
        result = compile_authoring(changed)
        self.assertEqual(result["diagnostics"], [])
        self.assertTrue(
            result["digest"] != baseline["digest"] or result["index"] != baseline["index"]
        )

        changed = ruleset()
        changed["rules"]["procedures"][0]["id"] = "act2"
        changed["rules"]["actions"][0]["procedure"] = "hero.procedure.act2"
        changed["rules"]["book_links"][0]["procedure"] = "hero.procedure.act2"
        result = compile_authoring(changed)
        self.assertEqual(result["diagnostics"], [])
        self.assertTrue(
            result["digest"] != baseline["digest"] or result["index"] != baseline["index"]
        )

        changed = ruleset()
        changed["rules"]["owners"][0]["scope"] = "party"
        result = compile_authoring(changed)
        self.assertEqual(result["diagnostics"], [])
        self.assertNotEqual(result["index"], baseline["index"])

        changed = ruleset()
        changed["rules"]["zones"][0]["visibility"] = "public"
        result = compile_authoring(changed)
        self.assertEqual(result["diagnostics"], [])
        self.assertNotEqual(result["index"], baseline["index"])

    def test_a_digest_change_does_not_close_p1a_12(self):
        import sys
        from pathlib import Path

        root = Path(__file__).resolve().parents[2]
        bound = sys.modules.get("tools")
        if bound is not None:
            origin = Path(next(iter(getattr(bound, "__path__", [""])))).resolve()
            if origin != (root / "tools").resolve():
                self.fail(
                    f"tools is already {origin}, so tools.quality.acceptance "
                    "is not the repository checker"
                )
        sys.path.insert(0, str(root))
        from tools.quality.acceptance import load, load_base, validate

        requirements, locks, approvals = load(root)
        self.assertEqual(
            validate(
                requirements,
                locks,
                approvals,
                root,
                run_test=None,
                base=load_base(root),
            ),
            [],
        )
        item = next(row for row in requirements["requirements"] if row["id"] == "P1A-12")
        evidence = " ".join(str(value) for value in (item.get("evidence") or {}).values())
        self.assertNotIn("test_field_consumers.py", evidence)
        self.assertNotIn("README.md", evidence)
        self.assertIn("behavioural_test", item["required_evidence"])
