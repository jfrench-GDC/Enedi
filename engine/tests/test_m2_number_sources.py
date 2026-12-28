"""An action's number comes from the source its author chose, never from a shared name."""

import copy
import json
import unittest

from dmcore import core_bridge, procedures, systems
from dmcore.engine import EngineError
from dmcore.procedures import ProcedureError

from tests.test_m2_journeys import Seated, Table


def _number(rid, initial, **extra):
    return {"id": rid, "label": rid.title(), "min": 0, "max": 20, "initial": initial,
            "owner": "personal", **extra}


def _action(pid, steps, **extra):
    return {"id": pid, "label": pid.title(), "actor": "self", "player_action": True,
            "inputs": [], "outputs": [], "steps": steps, **extra}


def _add(amount):
    return [{"op": "adjust", "resource": "store", "amount": amount}]


def book(source=None, **changes):
    """``push`` takes a number called force. A resource and a value share that name."""
    slot = {"name": "force", "type": "number"}
    if source:
        slot["source"] = {"ref": source}
    return {
        "version": 1, "revision": "1", "binding_version": 2,
        "resources": [_number("force", 4), _number("focus", 2),
                      {**_number("store", 0), "max": 99, "owner": "shared"}],
        "values": [{"id": "limit", "type": "number", "initial": 7},
                   {"id": "open", "type": "switch", "initial": True}],
        "procedures": [
            _action("push", _add({"ref": "input.force"}), inputs=[slot]),
            _action("rest", _add({"lit": 1})),
        ],
        **changes,
    }


class NumberSources(Seated):
    def test_a_number_reads_its_chosen_source_and_not_its_namesake(self):
        for at, (source, expected) in enumerate(
                [("resource.focus", 2), ("value.limit", 7), ("resource.force", 4)]):
            with self.subTest(source=source):
                name = self.publish(book(source), name=f"chosen-{at}")
                # The author's document keeps the choice. The table's has it resolved.
                kept = systems.profile_for(name, book=True)["procedures"]["procedures"][0]
                self.assertEqual(kept["inputs"][0]["source"], {"ref": source})
                table = Table(name)
                pinned = table.engine.procedure_doc["procedures"][0]
                self.assertEqual(pinned["inputs"], [])
                self.assertEqual(pinned["steps"][0]["amount"], {"ref": source})
                table.play("ada", "push", command_id="once")
                self.assertEqual(table.value("ada", "store"), expected)
                table.reload().play("ada", "push", command_id="once")
                self.assertEqual(table.value("ada", "store"), expected)
                self.replayed(table)

    def test_an_action_that_changes_its_source_uses_the_number_it_started_with(self):
        spent = {"op": "adjust", "resource": "focus",
                 "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "input.force"}]}}
        for name, steps, cost in (
            ("step", [spent, *_add({"ref": "input.force"})], []),
            ("cost", _add({"ref": "input.force"}), [{"resource": "focus", "amount": 2}]),
            ("bare", [spent, *_add({"ref": "force"})], []),
        ):
            with self.subTest(name=name):
                chosen = book("resource.focus")
                chosen["procedures"][0].update(steps=steps, cost=cost)
                table = Table(self.publish(chosen, name=f"start-{name}"))
                table.play("ada", "push")
                self.assertEqual((table.value("ada", "store"), table.value("ada", "focus")), (2, 0))
                self.replayed(table)
                # An older book, where the names decide, plays the same.
                older = copy.deepcopy(chosen)
                del older["binding_version"], older["procedures"][0]["inputs"][0]["source"]
                older["resources"] = [row for row in older["resources"] if row["id"] != "force"]
                older = json.loads(json.dumps(older).replace("input.force", "input.focus")
                                   .replace('"force"', '"focus"'))
                if name == "bare":
                    continue  # Only a chosen source lets a step leave out "input.".
                before = Table(self.publish(older, name=f"older-{name}"))
                before.play("ada", "push")
                self.assertEqual((before.value("ada", "store"), before.value("ada", "focus")), (2, 0))

    def test_renaming_the_namesake_changes_nothing(self):
        document = book("resource.focus")
        document["resources"][0]["id"] = "vigour"
        table = Table(self.publish(document))
        table.play("ada", "push")
        self.assertEqual(table.value("ada", "store"), 2)

    def test_a_number_without_a_usable_source_cannot_be_published(self):
        for source in (None, "resource.gone", "value.force", "value.open", "track.force"):
            with self.subTest(source=source):
                document = book(source)
                found = procedures.diagnose(document)
                self.assertEqual([row["path"] for row in found], ["procedures.push.inputs.force.source"])
                with self.assertRaisesRegex(ProcedureError, "inputs/0/source"):
                    core_bridge.lower_inputs(document)
                with self.assertRaises(ProcedureError):
                    systems.save_profile({"id": "open", "name": "open", "family": "blank",
                                          "procedures": document, "procedures_intent": "replace"})

    def test_a_requirement_and_a_helper_read_the_chosen_source(self):
        document = book("resource.focus")
        push = document["procedures"][0]
        push["available"] = {"calc": "gte", "of": [{"ref": "input.force"}, {"lit": 3}]}
        push["steps"] = [{"op": "call", "procedure": "add", "inputs": {"force": {"ref": "input.force"}}}]
        document["procedures"].append(_action(
            "add", _add({"ref": "input.force"}), player_action=False,
            inputs=[{"name": "force", "type": "number"}]))
        # Force is 4 and would pass. Focus is 2 and does not.
        table = Table(self.publish(document))
        self.assertEqual(table.offer("ada", "push")["blocked"], "Requirement not met")
        self.assertEqual(table.offer("ada", "rest")["blocked"], "")
        with self.refused(table):
            table.play("ada", "push")
        push["available"]["of"][1]["lit"] = 2
        table = Table(self.publish(document, name="open"))
        table.play("ada", "push")
        self.assertEqual(table.value("ada", "store"), 2)

    def test_a_helper_call_cannot_override_an_actions_own_source(self):
        document = book("resource.focus")
        document["procedures"][1]["steps"] = [
            {"op": "call", "procedure": "push", "inputs": {"force": {"lit": 9}}}]
        self.assertIn("the called action reads force from its own source",
                      [row["message"] for row in procedures.diagnose(document)])
        del document["procedures"][1]["steps"][0]["inputs"]
        table = Table(self.publish(document))
        table.play("ada", "rest")
        self.assertEqual(table.value("ada", "store"), 2)

    def test_a_source_bound_to_the_sheet_keeps_its_read_timing_and_missing_rule(self):
        document = book("resource.focus")
        document["resources"][1].update(
            sheet={"field": "depth"}, missing="required", read="execution")
        # The sheet number called force is a decoy. The source is Focus, read from Depth.
        scene = {"party": [{"id": "ada", "name": "Ada", "hp": 9, "fields": {"force": 9, "depth": 3}},
                           {"id": "bo", "name": "Bo", "hp": 9, "fields": {"force": 9}}]}
        table = Table(self.publish(document), scene=scene)
        table.play("ada", "push")
        self.assertEqual(table.value("ada", "store"), 3)
        table.engine.campaign.entities["ada"].data["fields"]["depth"] = 5
        table.play("ada", "push")
        self.assertEqual(table.value("ada", "store"), 8)
        blocked = table.offer("bo", "push")["blocked"]
        self.assertIn("The sheet has no number for depth", blocked)
        # The number stops only the actions that need it.
        self.assertEqual(table.offer("bo", "rest")["blocked"], "")
        table.play("bo", "rest")
        self.assertNotIn("focus", [row["id"] for row in table.panel("bo")["resources"]])
        # Only the player whose sheet it is learns that the number is missing.
        self.assertEqual(table.offer("ada", "push")["blocked"], "")
        self.assertNotIn("depth", str(table.panel("ada")).lower())
        with self.refused(table):
            table.play("bo", "push")

    def test_a_rehearsal_reads_the_chosen_source(self):
        document = book("resource.focus")
        # An unfinished action elsewhere in the draft does not stop this one.
        document["procedures"].append(_action(
            "later", _add({"ref": "input.force"}), inputs=[{"name": "force", "type": "number"}]))
        tried = procedures.dispatch({"command": "sample", "document": document, "procedure": "push"})
        self.assertEqual(tried["result"]["changes"], ["Store · 0 → 2"])
        later = procedures.dispatch({"command": "sample", "document": document, "procedure": "later"})
        self.assertIsNone(later["result"])
        self.assertEqual(later["diagnostics"][0]["path"], "procedures.later.inputs.force.source")

    def test_an_older_book_and_its_saved_table_keep_their_rule(self):
        document = book()
        del document["binding_version"]
        before = copy.deepcopy(document)
        self.assertEqual(core_bridge.lower_inputs(document), before)
        table = Table(self.publish(document))
        self.assertEqual(table.engine.procedure_doc["procedures"][0]["inputs"],
                         before["procedures"][0]["inputs"])
        table.play("ada", "push")
        self.assertEqual(table.reload().value("ada", "store"), 4)
        document["procedures"][0]["inputs"][0]["source"] = {"ref": "resource.focus"}
        self.assertIn("a chosen source needs binding version 2",
                      [row["message"] for row in procedures.diagnose(document)])


if __name__ == "__main__":
    unittest.main()
