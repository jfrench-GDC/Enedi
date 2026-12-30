"""Rules an author names, on the installed runtime with Python play switched off.

A step reads the balance its author chose. A balance that merely shares a name
with an older game's rule is unrelated in a book that names its sources.
"""

import unittest

from dmcore import core_bridge, procedures
from dmcore.engine import Engine, EngineError
from dmcore.session import execute_action

from tests._util import FakeRoller
from tests.test_m2_strike import RustStrike, _offer, _pool, _wounds


def _balance(name, initial, **more):
    return {"id": name, "label": name.title(), "min": 0, "max": 20, "initial": initial,
            "owner": "personal", **more}


def _action(name, steps, **more):
    return {**procedures.construct(name, name.title(), steps, **more), "player_action": True}


def _book(actions, *, older=False, **sections):
    doc = procedures.document(actions, revision="named-rules", **sections)
    if not older:
        doc["binding_version"] = 2
    return doc


def _faults(doc):
    return [(row["path"], row["message"]) for row in procedures.publication_errors(doc)]


def _strike(**more):
    return _action("strike", [{
        "op": "strike", "attribute": "Tide", "damage": 2, "ac": 10, "cost": 1, "sides": 20,
        **more,
    }])


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class NamedRules(unittest.TestCase):
    setUp = RustStrike.setUp
    _open = RustStrike._open

    def _act(self, engine, action, faces=(), command=None, **more):
        engine.roller = FakeRoller(faces=list(faces))
        return execute_action(
            {"type": "kernel_action", "actor": "ada", "action": action, "command_id": command or action,
             **more},
            engine,
        )

    def _wound(self, name, doc, face):
        with core_bridge.python_gameplay_disabled():
            engine = self._open(name, doc)
            self._act(engine, "strike", [face], target="bo")
            self._act(engine, "strike", [face], target="bo")
            restored = Engine(self.store.load_campaign(name), store=self.store, roller=FakeRoller())
            self.assertEqual(_wounds(restored, "bo"), _wounds(engine, "bo"))
            self.assertEqual(_pool(restored, "ada"), {"Tide": 2})
            return _wounds(restored, "bo")

    def test_a_strike_is_lowered_only_by_the_balance_it_names(self):
        for index, (penalty, balances, wound) in enumerate([
            ("dread", [_balance("dread", 3)], 0),
            ("murk", [_balance("murk", 3)], 0),
            ("dread", [_balance("dread", 2)], 2),
            ("dread", [_balance("dread", 0), _balance("omen", 9)], 2),
            (None, [_balance("omen", 9)], 2),
        ]):
            with self.subTest(index=index):
                more = {"penalty": penalty} if penalty else {}
                doc = _book([_strike(**more)], resources=balances)
                doc["pool"] = {"Tide": 3}
                self.assertEqual(self._wound(f"named-{index}", doc, 12), wound)

    def test_an_older_book_keeps_the_balance_its_strike_always_read(self):
        doc = _book([_strike()], older=True, resources=[_balance("omen", 3)])
        doc["pool"] = {"Tide": 3}
        self.assertEqual(self._wound("older-strike", doc, 12), 0)

    def test_a_strike_cannot_name_a_balance_the_book_lacks(self):
        self.assertIn("procedures.strike.steps.0.penalty",
                      [path for path, _ in _faults(_book([_strike(penalty="dread")]))])

    def test_a_botch_is_told_apart_from_a_miss(self):
        pool = _action("pool", [
            {"op": "roll", "as": "dice", "count": {"lit": 3}, "sides": 10, "mode": "successes",
             "success_at": 7, "cancel_ones": True, "botch": True},
            {"op": "adjust", "resource": "tally", "set": {"read": "dice", "reading": "margin"}},
        ])
        for name, faces, older, tally in [
            ("botch", [1, 1, 8], False, -1),
            ("miss", [2, 3, 4], False, 0),
            ("hit", [1, 8, 9], False, 1),
            ("older", [1, 1, 8], True, 0),
        ]:
            with self.subTest(name), core_bridge.python_gameplay_disabled():
                doc = _book([pool], older=older, resources=[_balance("tally", 5, min=-5)])
                engine = self._open(f"pool-{name}", doc)
                self._act(engine, "pool", faces)
                self.assertEqual(self._held(engine, "tally"), tally)

    def _held(self, engine, name, actor="ada"):
        from dmcore.procedure_play import panel
        rows = panel(engine, engine.campaign.entities[actor])["resources"]
        return next(row["current"] for row in rows if row["id"] == name)

    def test_only_an_older_book_rolls_by_one_familys_rules(self):
        check = _action("check", [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "instrument": "family",
             "family": "d20", "call": "check", "with": {"dc": {"lit": 12}}},
        ])
        pool = _action("pool", [
            {"op": "roll", "as": "die", "count": {"lit": 3}, "sides": 10,
             "instrument": "storyteller", "mode": "successes", "difficulty": {"lit": 6}},
        ])
        for action in (check, pool):
            path = f"procedures.{action['id']}.steps.0.instrument"
            self.assertIn(path, [at for at, _ in _faults(_book([action]))])
            self.assertNotIn(path, [at for at, _ in _faults(_book([action], older=True))])

    def _hexes(self, allowed):
        return _book(
            [_action("hex", [{"op": "condition", "id": "sprain", "target": "other",
                              "duration": {"turns": 2}}]),
             _action("mend", [{"op": "condition", "id": "sprain", "target": "other",
                               "remove": True}])],
            conditions=[{"id": "sprain", "label": "Sprain", "other_write": allowed}],
        )

    def _afflicted(self, engine):
        return [row["owner"] for row in engine.campaign.procedure_state.get("conditions") or []]

    def test_a_permitted_condition_reaches_the_other_seat_and_can_be_cured(self):
        with core_bridge.python_gameplay_disabled():
            engine = self._open("hexes", self._hexes(True))
            offer = _offer(engine, "ada", "hex")
            self.assertEqual((offer["blocked"], [row["id"] for row in offer["targets"]]), ("", ["bo"]))
            self._act(engine, "hex", target="bo")
            self._act(engine, "hex", target="bo")
            engine = Engine(self.store.load_campaign("hexes"), store=self.store, roller=FakeRoller())
            self.assertEqual(self._afflicted(engine), ["bo"])
            engine.campaign.entities["bo"].data["hidden"] = True
            with self.assertRaisesRegex(EngineError, "No available target"):
                self._act(engine, "mend", target="bo", command="mend-unseen")
            self.assertEqual(self._afflicted(engine), ["bo"])
            engine.campaign.entities["bo"].data["hidden"] = False
            self._act(engine, "mend", target="bo")
            self.assertEqual(self._afflicted(engine), [])

    def test_a_condition_without_permission_stops_publication_and_play(self):
        doc = self._hexes(False)
        self.assertIn("procedures.hex.steps.0.target", [path for path, _ in _faults(doc)])
        with core_bridge.python_gameplay_disabled():
            engine = self._open("no-hexes", doc)
            self.assertTrue(_offer(engine, "ada", "hex")["blocked"])
            with self.assertRaises(EngineError):
                self._act(engine, "hex", target="bo")
            self.assertEqual(self._afflicted(engine), [])


if __name__ == "__main__":
    unittest.main()
