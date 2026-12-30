"""Requirement 05. The four ways a rule may run, at a table."""

import unittest

from tests.host import EngineError, call, run, seat
from tests.steps import construct, document

# What each way asks for before the rule runs, and who answers.
ASKS = {
    "manual": ("waiting_choice", "This action waits for you before it runs.", None),
    "assisted": ("waiting_choice", "Confirm this action before it runs.", None),
    "adjudicated": ("waiting_participant", "Approve this action before it runs.", "gm"),
}


def _document(level=None):
    body = construct("wait", "Wait", [
        {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
        {"op": "set", "name": "n", "type": "number", "value": {"lit": 1}},
    ], outputs=[{"name": "n", "type": "number"}])
    body["player_action"] = True
    if level:
        body["automation_level"] = level
    return document([body], revision="auto", resources=[
        {"id": "mark", "label": "Mark", "min": 0, "max": 9, "initial": 0, "owner": "personal"}])


class FourModes(unittest.TestCase):
    def test_requirement_05_each_mode_waits_for_whoever_it_names(self):
        """05. Automated, Assisted, Manual, and Adjudicated each run on the Rust table."""
        for level, (status, prompt, participant) in ASKS.items():
            with self.subTest(level=level):
                asked = run(_document(level), "wait")
                self.assertEqual((asked["status"], asked["reason"], asked["outputs"]), (status, "", {}))
                self.assertEqual(
                    {key: asked["waiting"].get(key)
                     for key in ("kind", "prompt", "automation", "options", "participant")},
                    {"kind": status, "prompt": prompt, "automation": level, "participant": participant,
                     "options": [{"id": "proceed", "label": "Continue"}]})
                done = call("resume", asked, {"option": "proceed"})
                self.assertEqual((done["status"], done["outputs"]), ("completed", {"n": 1}))
        for level in (None, "automated"):
            done = run(_document(level), "wait")
            self.assertEqual((done["status"], done["outputs"]), ("completed", {"n": 1}))

    def test_requirement_05_a_seat_plays_all_four_modes(self):
        """05. All four modes run on the Rust table."""
        for level in (None, "automated", *ASKS):
            with self.subTest(level=level):
                engine = seat(_document(level), f"mode-{level or 'unsaid'}")
                self.addCleanup(engine.store.close)
                table = engine.table
                waits = level in ASKS
                self.assertEqual(engine.press("pc", "wait")["outcome"]["id"], "waiting" if waits else "resolved")
                self.assertEqual(table.value("pc", "mark"), int(not waits))
                if not waits:
                    continue
                table.reload()
                buttons = {row["label"]: row["id"] for row in table.panel("pc")["actions"]}
                if level == "adjudicated":
                    self.assertNotIn("Continue", buttons)
                    with self.assertRaises(EngineError):
                        table.ask("pc", "/api/act", {"op": "procedure_answer", "value": "proceed"})
                    self.assertEqual(table.value("pc", "mark"), 0)
                    table.ask("gm", "/api/gm/act", {"op": "procedure_answer", "value": "proceed"})
                else:
                    engine.press("pc", buttons["Continue"])
                self.assertEqual(table.value("pc", "mark"), 1)


if __name__ == "__main__":
    unittest.main()
