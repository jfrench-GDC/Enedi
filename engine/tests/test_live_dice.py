"""A seated custom die rolls its authored faces, and a condition modifies only its action."""

import json
import unittest

from tests.host import Engine, call, diagnose, run, seat
from tests.steps import construct, document

OMEN = {"id": "omen", "label": "Omen", "faces": [
    {"value": {"number": 99}, "weight": 1},
    {"value": {"symbol": "omen"}, "weight": 1},
]}


def _check(name, label):
    row = construct(
        name, label,
        [
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "roll", "reading": "margin"}, {"lit": 0}]}},
        ],
        outputs=[{"name": "success", "type": "boolean"}],
    )
    row["player_action"] = True
    return row


def _mark(duration):
    row = construct("mark", "Mark", [
        {"op": "condition", "id": "frightened", "target": "self", "duration": duration}])
    row["player_action"] = True
    return row


def _omen():
    row = _check("omen-check", "Omen")
    row["steps"][0]["instrument"] = "omen"
    return row


def _book(rows, revision, **more):
    return document(rows, revision=revision, conditions=[{
        "id": "frightened", "label": "Frightened", "modifiers": [{"target": "search", "delta": -2}],
    }], **more)


def _again(engine):
    """The same table, opened from its file."""
    return Engine(engine.store.load_campaign(engine.campaign.id), store=engine.store)


def _conditions(engine):
    return engine.campaign.procedure_state.get("conditions") or []


class TestLiveDice(unittest.TestCase):
    def seat(self, body, name, faces):
        engine = seat(body, name, faces=faces)
        self.addCleanup(engine.store.close)
        self.addCleanup(engine.store.shelf.cleanup)
        return engine

    def test_a_custom_die_uses_the_tables_dice_for_its_faces(self):
        body = document([_omen()], revision="omen", instruments=[OMEN])
        self.assertFalse(diagnose(body))
        engine = self.seat(body, "omen-live", [1])
        self.assertEqual(engine.offers("pc")["omen-check"], "")
        engine.press("pc", "omen-check")
        self.assertEqual(engine.campaign.procedure_state["tape"][-1]["faces"], [99])

    def test_a_symbol_face_reaches_the_tape(self):
        body = document([_omen()], revision="omen-symbol", instruments=[OMEN])
        engine = self.seat(body, "omen-symbol", [2])
        self.assertFalse(engine.press("pc", "omen-check")["hit"])
        self.assertEqual(engine.campaign.procedure_state["tape"][-1]["faces"], ["omen"])

    def test_a_condition_modifies_its_action_and_leaves_the_others_open(self):
        body = _book([_check("search", "Search"), _check("look", "Look"), _mark({"turns": 1})], "frightened")
        self.assertFalse(diagnose(body))
        engine = self.seat(body, "frightened-live", [4, 4])
        offered = {"search": "", "look": "", "mark": ""}
        self.assertEqual({**engine.offers("pc"), **offered}, engine.offers("pc"))
        engine.press("pc", "mark")
        self.assertEqual({**engine.offers("pc"), **offered}, engine.offers("pc"))
        self.assertFalse(engine.press("pc", "search")["hit"])
        self.assertTrue(engine.press("pc", "look")["hit"])
        self.assertEqual(engine.roller.history[-1].total, 4)

    def _frightened(self, turns, name):
        body = _book([_check("search", "Search"), _mark({"turns": turns})], f"frightened-{turns}")
        return self.seat(body, name, [4] * 9)

    def _search(self, engine):
        """A four ties the target of four, unless the condition takes two away."""
        engine.table.dice.queue = [4]
        return engine.press("pc", "search")["hit"]

    def test_custom_faces_a_condition_modifier_and_one_turn_expiry_survive_a_reload(self):
        """04. Custom faces, a condition modifier, and one-turn expiry survive a reload."""
        rows = [_omen(), _check("search", "Search"), _mark({"turns": 1})]
        body = _book(rows, "survive", instruments=[OMEN])
        self.assertFalse(diagnose(body))
        engine = self.seat(body, "survive-reload", [1])
        engine.press("pc", "omen-check")
        engine = _again(engine)
        self.assertEqual(engine.campaign.procedure_state["tape"][-1]["faces"], [99])

        engine.press("pc", "mark")
        engine = _again(engine)
        self.assertEqual(_conditions(engine)[0]["duration"]["turns"], 1)
        self.assertFalse(self._search(engine))
        engine.press("pc", "end-turn")
        engine = _again(engine)
        self.assertEqual(_conditions(engine), [])
        self.assertTrue(self._search(engine))

    def test_a_one_turn_condition_expires_across_save_and_reload(self):
        engine = self._frightened(1, "frightened-expire")
        engine.press("pc", "mark")
        engine = _again(engine)
        self.assertFalse(self._search(engine))
        ticked = call("tick", engine.table.session)
        self.assertEqual(ticked["conditions"], [])
        self.assertTrue(any(event.get("expired") == "frightened" for event in ticked["events"]))
        engine.press("pc", "end-turn")
        events = engine.campaign.procedure_state["events"]
        self.assertTrue(any(event.get("expired") == "frightened" for event in events))
        engine = _again(engine)
        self.assertEqual(_conditions(engine), [])
        self.assertTrue(self._search(engine))

    def test_a_saved_condition_counts_down_one_turn_at_a_time(self):
        engine = self._frightened(2, "frightened-two")
        engine.press("pc", "mark")
        engine = _again(engine)
        engine.press("pc", "end-turn")
        engine = _again(engine)
        self.assertFalse(self._search(engine))
        self.assertEqual(_conditions(engine)[0]["duration"]["turns"], 1)
        engine.press("pc", "end-turn")
        engine = _again(engine)
        self.assertTrue(self._search(engine))
        self.assertEqual(_conditions(engine), [])

    def test_a_condition_held_until_removed_survives_ticks_and_reload(self):
        body = _book([_mark({"until": "removed"})], "until")
        saved = json.loads(json.dumps(run(body, "mark", {"actor": "pc"})["session"]))
        for _ in range(2):
            saved = call("tick", saved)["session"]
        self.assertEqual(saved["conditions"][0]["id"], "frightened")
        self.assertEqual(saved["conditions"][0]["duration"], {"until": "removed"})
