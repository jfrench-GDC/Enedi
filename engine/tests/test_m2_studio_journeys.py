"""Live play of the two books that Studio's Play tab authors by clicks alone.

studio/src/tests/play_rules.rs writes each book with the page's own controls and
sends the saved result here on standard input:

    python -m tests.test_m2_studio_journeys harbour < book.json

Nothing in this file writes a rule. It publishes the book, seats Ada and Bo,
plays them, changes one authored value at a time and replays. Ids are found through the names the author typed.
"""

import json
import sys
import unittest
from copy import deepcopy

from tests import rust_table
from tests.test_m2_journeys import Seated, Table

BOOK: dict = {}


class StudioBook(Seated):
    def runTest(self):
        if not BOOK:
            self.skipTest("Studio sends the book")
        getattr(self, "play_" + BOOK["campaign"])(BOOK["book"])

    def put(self, draft):
        """Put the book that Studio published on this test's own shelf."""
        return draft["id"], rust_table.save_book(rust_table.shelf(), draft)

    def changed(self, kept, name, edit):
        """The same book with one authored value changed, published on its own."""
        other = {**deepcopy(kept), "id": name, "name": name}
        other.pop("revision", None)
        edit(other)
        rust_table.save_book(rust_table.shelf(), other)
        return name

    maxDiff = None

    def tried(self, table, **where):
        """Try it opens on what the live seats see."""
        scene = table.scene
        rows = [("pc", row) for row in scene["party"]] + [("npc", row) for row in scene["npcs"]]
        rows += [("enemy", row) for fight in scene.get("encounters") or [] for row in fight["enemies"]]
        people = [{"id": row["id"], "name": row["name"], "kind": kind, "location": where.get("start", ""),
                   "template": str(row.get("template_id") or "")} for kind, row in rows]
        shown = rust_table.call("try", table.campaign["document"], {"people": people, "seed": "7"})
        for actor in ("ada", "bo"):
            for key in ("zones", "actions", "resources", "tracks", "journey"):
                self.assertEqual(shown[actor].get(key), table.panel(actor).get(key), (actor, key))

    @staticmethod
    def named(kept, kind, label):
        return next(row["id"] for row in kept["procedures"][kind] if row["label"] == label)

    # -- a harbour -----------------------------------------------------------

    def play_harbour(self, book):
        name, kept = self.put(book)
        coin, grit, store, oil = (self.named(kept, "resources", word)
                                  for word in ("Coin", "Grit", "Store", "Lamp oil"))
        tide = self.named(kept, "tracks", "Tide")
        fact = self.named(kept, "facts", "The word at the gate")
        scene = {
            "starting_location": "the-quay",
            "locations": [{"id": "the-quay", "name": "The quay", "exits": ["the-tower"]},
                          {"id": "the-tower", "name": "The tower", "exits": ["the-quay"]}],
            "npcs": [{"id": "keeper", "name": "Keeper", "location": "the-quay"}],
            "facts": [{"id": fact, "text": "The word is ash."}],
            "encounters": [{"id": "ambush", "name": "Ambush", "location": "the-quay", "enemies": [
                {"id": "eel", "name": "Harbour eel", "template_id": "harbour-eel", "hp": 4}]}],
        }

        def play(ruleset, **more):
            return Table(ruleset, scene=scene, **more)

        table = play(name, rolls=[1])
        self.tried(table, start="the-quay")
        climb, ask, level = "travel-the-quay-the-tower", "talk-ask-about-the-lamp", "reward-second-circle"
        with self.refused(table):
            table.play("ada", climb)
        with self.refused(table):
            table.play("ada", level)

        # Kit, and a fight with a tagged weapon, a paid defence and a foe deck.
        self.assertIsNone(table.offer("ada", "attack-gaff"))
        self.assertIsNone(table.offer("bo", "equip-boat-hook"), "only Ada carries one")
        table.play("ada", "equip-boat-hook")
        table.play("ada", "attack-gaff", target="eel")
        table.reload()
        table.play("bo", "foe-turn")
        waiting = table.panel("bo")
        table.reload()
        self.assertEqual(table.panel("bo"), waiting)
        duck = next(row["id"] for row in waiting["actions"] if row["label"].startswith("Duck"))
        table.play("bo", duck)
        self.assertEqual((table.value("bo", grit), table.value("bo", coin), table.value("ada", coin)), (6, 2, 3))
        table.end_turn()
        table.play("ada", "attack-gaff", target="eel")
        self.assertEqual((table.value("ada", store), [foe["down"] for foe in table.panel("ada")["journey"]["foes"]]),
                         (6, [True]))

        # Talk opens the way. The place answers with water, and keeps its own oil.
        table.play("ada", ask)
        self.assertEqual((table.value("ada", oil), table.value("bo", oil)), (1, 1))
        told = table.play("ada", climb, command_id="climb")
        self.assertIn("Water on the steps.", json.dumps(told))
        self.assertEqual((table.value("ada", coin), table.clock(tide)), (1, 2))
        self.assertEqual((table.value("ada", oil), table.value("bo", oil)), (4, 1))
        table.play("ada", climb, command_id="climb")
        self.assertEqual((table.value("ada", coin), table.clock(tide)), (1, 2), "a retry pays nothing twice")

        # The tide opened a level. Each player takes their own.
        table.play("ada", level, "Body")
        table.play("bo", level, "Purse")
        self.assertEqual((table.value("ada", grit), table.value("bo", coin)), (9, 5))
        with self.refused(table):
            table.play("ada", level)
        table.end_turn()
        self.assertEqual((table.value("ada", grit), table.value("bo", grit)), (8, 5), "one turn of Soaked for everyone")
        table.end_turn()
        self.assertEqual(table.value("ada", grit), 8)
        shown = {actor: table.panel(actor) for actor in ("ada", "bo")}
        table.reload()
        self.assertEqual({actor: table.panel(actor) for actor in ("ada", "bo")}, shown)
        self.replayed(table)

        # One authored number moves its own consequence and nothing else.
        def dearer(other):
            other["world"]["places"]["the-quay"]["connections"][0]["cost"][0]["amount"] = 1
        cheap = play(self.changed(kept, "cheaper", dearer), rolls=[1])
        cheap.play("ada", ask)
        cheap.play("ada", climb)
        self.assertEqual((cheap.value("ada", coin), cheap.clock(tide), cheap.value("ada", oil)), (2, 2, 4))

        def harder(other):
            other["procedures"]["journeys"]["topics"][0]["check"]["against"] = 8
        hard = play(self.changed(kept, "harder", harder), rolls=[1])
        hard.play("ada", ask)
        with self.refused(hard):
            hard.play("ada", climb)
        self.assertEqual(hard.value("ada", coin), 3)

    # -- a deckbuilder -------------------------------------------------------

    def play_stalls(self, book):
        name, kept = self.put(book)
        coin, store = (self.named(kept, "resources", word) for word in ("Coin", "Store"))
        opened = Table(name)
        self.tried(opened)

        def pile(table, actor, zone):
            return next(row for row in table.panel(actor)["zones"] if row["id"] == zone)

        def cards(table, actor, zone):
            return [row["label"] for row in pile(table, actor, zone).get("cards") or []]

        def hidden(table, *more):
            """Ada holds nothing that names what Bo holds: not now, not in what came before."""
            for shown in (table.panel("ada"), table.ask("ada", "/api/state"), *more):
                text = json.dumps(shown)
                self.assertNotIn("nspoken", text)

        table = opened
        self.assertEqual((cards(table, "ada", "hand"), cards(table, "bo", "hand")), (["Spark"] * 2, ["Unspoken"] * 2))
        hidden(table)
        table.play("ada", "draw-draw")
        with self.refused(table, "Hand is full"):
            table.play("ada", "draw-draw")
        table.play("ada", "play-light-a-spark")
        self.assertEqual((table.value("ada", coin), table.value("bo", coin)), (4, 3))
        table.play("ada", "buy-buy", "Wave for 2 Coin")
        self.assertEqual((table.value("ada", coin), table.value("ada", store)), (2, 6), "the wave set off its rule")
        self.assertEqual((cards(table, "bo", "stall"), pile(table, "bo", "supply")["count"]), (["Wave"], 2))

        # A commitment against a hand nobody else may see, retried and reloaded.
        first = table.play("ada", "commit-face-them", "Spark, 2 sun", target="bo", command_id="face")
        again = table.play("ada", "commit-face-them", target="bo", command_id="face")
        self.assertEqual((first["outcome"]["id"], table.value("bo", store)), ("failure", 6), "two suns against Bo's two and one more")
        hidden(table, first, again)
        table.reload()
        hidden(table)
        after = table.play("ada", "commit-face-them", target="bo", command_id="face")
        self.assertEqual(table.value("bo", store), 6)
        hidden(table, after)

        # The deck comes back from the spent pile, and a hand changes owner.
        table.play("ada", "draw-draw")
        table.play("ada", "draw-draw")
        self.assertEqual(pile(table, "ada", "hand")["count"], 3)
        self.assertEqual(pile(table, "ada", "spent")["count"], 0, "it went back into the deck")
        with self.refused(table):
            table.play("ada", "pass-hand-over", target="ada")
        self.replayed(table)

        # The icon, the commitment and the price each move only their own result.
        def edit(key, change):
            other = Table(self.changed(kept, key, change))
            self.assertEqual(cards(other, "ada", "hand"), ["Spark"] * 2, "the deal is the same")
            return other

        def bright(other):
            next(row for row in other["procedures"]["cards"] if row["id"] == "spark")["icons"] = {"sun": 4}
        icon = edit("bright", bright)
        won = icon.play("ada", "commit-face-them", "Spark, 4 sun", target="bo")
        self.assertEqual((won["outcome"]["id"], icon.value("ada", store), icon.value("ada", coin)), ("success", 6, 3))

        def deeper(other):
            other["procedures"]["journeys"]["cards"]["commits"][0]["most"] = 2
        easy = edit("deeper", deeper)
        won = easy.play("ada", "commit-face-them", "Spark, 2 sun", "Spark, 2 sun", target="bo")
        self.assertEqual((won["outcome"]["id"], easy.value("ada", store), easy.value("ada", coin)), ("success", 6, 3))

        def price(other):
            other["procedures"]["journeys"]["cards"]["markets"][0]["prices"]["wave"] = 3
        dear = edit("dear", price)
        dear.play("ada", "buy-buy", "Wave for 3 Coin")
        self.assertEqual((dear.value("ada", coin), dear.value("ada", store), dear.value("bo", coin)), (0, 6, 3))
        with self.refused(dear):
            dear.play("ada", "buy-buy")


del Seated

if __name__ == "__main__":
    # The same names a collected test sees, so the book reaches the right copy.
    from tests import test_m2_studio_journeys as here

    here.BOOK.update(campaign=sys.argv[1], book=json.load(sys.stdin))
    unittest.main(module=here, argv=sys.argv[:1])
