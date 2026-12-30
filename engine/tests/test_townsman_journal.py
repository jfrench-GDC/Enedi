"""Charles's first sight of the Red Townsman has its own journal entry (D-037).

"The Crimson Procession" is the Abbey Gate passage: Charles looks toward the
abbey from the chapel gate and sees the townsfolk filing in. It must not open
when the Townsman steps out of the fog. That moment is "The Man in the Fog".
"""
import re

from dmcore.engine import Engine
from dmcore.scenario import load_scenario

from ._util import BaseTest
from .test_dicebound import dock, go

NEW = "townsman-first"
GATE = "red-procession"


def _book(sc):
    return {e["id"]: e for e in sc.journal}


def _unlock(entry):
    unlock = entry["unlock"]
    return {("on" if k is True else k): v for k, v in unlock.items()}


def _unlocked(eng):
    return list(eng._resolve("pc").data.get("journal_unlocked") or [])


class TestTheTownsmansOwnEntry(BaseTest):
    def setUp(self):
        self.sc = load_scenario("tests/python_games/scenarios/nightmare_dicebound.yaml")
        self.book = _book(self.sc)

    def test_the_new_entry_is_authored_for_the_townsmans_first_appearance(self):
        entry = self.book[NEW]
        self.assertEqual(entry["title"], "The Man in the Fog")
        self.assertEqual(_unlock(entry), {"on": "see_enemy", "enemy": "red-procession"})
        words = len(entry["text"].split())
        self.assertTrue(60 <= words <= 100, words)

    def test_the_new_entry_keeps_to_what_charles_has_seen(self):
        text = self.book[NEW]["text"].lower()
        for banned in ("harbour inn", "room 3", "abbey", "church", "procession", "barrel", "bell"):
            self.assertNotIn(banned, text, banned)
        self.assertRegex(text, r"\balive\b")
        self.assertIn("jamerson", text)
        self.assertIn("scripture", text)
        self.assertNotIn("until it is not", text)
        self.assertNotRegex(text, r"\b(center|color|honor)\b")

    def test_the_crimson_procession_belongs_only_to_the_abbey_gate(self):
        entry = self.book[GATE]
        self.assertEqual(entry["title"], "The Crimson Procession")
        self.assertTrue(entry["text"].strip().startswith("They came from the fog"))
        self.assertEqual(_unlock(entry), {"on": "examine", "feature": "chapel-gate"})
        # The gate feature exists in the square, and nothing else opens the entry.
        square = self.sc.locations["the-town-square"]
        self.assertIn("chapel-gate", [f["id"] for f in square.features])
        townsman = [e["id"] for e in self.sc.journal
                    if _unlock(e).get("enemy") == "red-procession"]
        self.assertEqual(townsman, [NEW])

    def test_entry_ids_are_unique_and_the_scenario_validates(self):
        ids = [e["id"] for e in self.sc.journal]
        self.assertEqual(len(ids), len(set(ids)))
        self.assertEqual([i for i in self.sc.validate() if "journal" in i], [])

    def test_validation_catches_a_duplicate_or_dangling_trigger(self):
        self.sc.journal.append({**self.book[NEW]})
        self.assertTrue(any("authored twice" in i for i in self.sc.validate()))
        self.sc.journal.pop()
        self.book[NEW]["unlock"]["enemy"] = "no-such-foe"
        self.assertTrue(any(i.startswith("warning:") and "no-such-foe" in i
                            for i in self.sc.validate()))
        self.book[NEW]["unlock"] = {"on": "enter", "location": "nowhere"}
        self.assertTrue(any("unknown location 'nowhere'" in i for i in self.sc.validate()))
        self.book[NEW]["unlock"] = {"on": "sulk"}
        self.assertTrue(any("unknown trigger 'sulk'" in i for i in self.sc.validate()))


class TestTheTownsmanOpensIt(BaseTest):
    def _foe_arrives(self, eng):
        pc = eng._resolve("pc")
        here = eng.campaign.current_location
        for e in eng.campaign.entities.values():
            if e.kind == "enemy" and e.data.get("encounter") == "red-procession":
                e.data["location"] = here
        eng._scene(pc, create=True)["threat"] = True
        eng._journal_see_enemies_here(pc)

    def test_seeing_the_townsman_opens_the_man_in_the_fog_and_not_the_procession(self):
        _, eng, _ = dock()
        self.assertNotIn(NEW, _unlocked(eng))
        self._foe_arrives(eng)
        self.assertIn(NEW, _unlocked(eng))
        self.assertNotIn(GATE, _unlocked(eng))
        cards = {c["id"]: c for c in eng.journal_for("pc")}
        self.assertEqual(cards[NEW]["title"], "The Man in the Fog")

    def test_it_is_written_once_and_survives_save_and_load(self):
        _, eng, store = dock()
        self._foe_arrives(eng)
        self._foe_arrives(eng)
        self.assertEqual(_unlocked(eng).count(NEW), 1)
        eng._save()
        reloaded = store.load_campaign("test-camp")
        again = Engine(reloaded, store)
        self.assertIn(NEW, list(again._resolve("pc").data.get("journal_unlocked") or []))
        self.assertEqual(
            [e["id"] for e in again.campaign.entities["pc"].data["journal_book"]
             if e["id"] in (NEW, GATE)].count(NEW), 1)

    def test_examining_the_chapel_gate_opens_the_crimson_procession(self):
        _, eng, _ = dock()
        go(eng, "the-causeway")
        go(eng, "the-town-square")
        self.assertNotIn(GATE, _unlocked(eng))
        # Walking into the square, where the Townsman stands, does not open it.
        eng.examine("pc", "chapel-gate")
        self.assertIn(GATE, _unlocked(eng))

    def test_the_drawn_townsman_in_the_alley_also_opens_the_new_entry(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        eng._raise_threat(eng._scene(pc, create=True))
        eng._draw_threat()
        eng._journal_see_enemies_here(pc)
        self.assertIn(NEW, _unlocked(eng))
        self.assertNotIn(GATE, _unlocked(eng))


class TestTheDesignEditorCanReachIt(BaseTest):
    def test_the_journal_card_offers_every_engine_trigger_with_bound_menus(self):
        import pathlib
        js = (pathlib.Path(__file__).resolve().parents[1] / "dmcore" / "web" / "design_mode.js").read_text()
        ons = re.search(r"const UNLOCK_ONS = \[(.*?)\];", js).group(1)
        for trigger in ("enter", "see_enemy", "defeat", "recall", "examine", "learn", "read", "talk", "start"):
            self.assertIn(f'"{trigger}"', ons)
        for key in ("location", "item", "fact", "feature", "npc", "enemy"):
            self.assertIn(f'unlockSelect(i, "{key}"', js)
        self.assertNotIn('data-journal-bind="${i}:unlock.item" type="text"', js)
