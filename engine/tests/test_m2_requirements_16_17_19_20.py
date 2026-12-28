"""One live test for each clause of requirements 16, 17, 19 and 20, and the
place- and object-owned clauses of requirement 14.

Every table here is a blank book saved, pinned and played through the seated
command route with Python gameplay switched off. Each test plays the clause,
changes one authored value to see play follow it, and checks that what the
clause does not name stayed where it was.
"""

import json
from copy import deepcopy

from dmcore import creation, systems
from dmcore.contract import compile_profile

from tests.test_m2_journeys import WORLD, Seated, Table, _document


def _roll(against, *plus, sides=6):
    return {"dice": {"count": 1, "sides": sides}, "against": against, "plus": list(plus)}


def _change(resource, by, **more):
    return {"do": "change", "resource": resource, "by": by, **more}


class Clauses(Seated):
    def table(self, journeys, *, rolls=None, scene=None, world=None, kit=None, name="book",
              seed=7, profile=None, **sections):
        ruleset = self.publish(_document(journeys, **sections), world=world, kit=kit, name=name,
                               **(profile or {}))
        return Table(ruleset, rolls=rolls, scene=scene, seed=seed)

    def won(self, table, *command):
        return table.play(*command)["outcome"]["id"] == "success"

    def carried(self, table, actor="ada"):
        return [(row["label"], bool(row.get("worn"))) for row in table.panel(actor)["journey"].get("items", [])]

    def reloaded(self, table):
        shown = {actor: table.panel(actor) for actor in ("ada", "bo")}
        table.reload()
        self.assertEqual({actor: table.panel(actor) for actor in ("ada", "bo")}, shown)


class Requirement14(Clauses):
    def oil(self, tower=4):
        world = deepcopy(WORLD)
        world["places"]["quay"]["connections"] = [{"to": "tower"}]
        world["places"]["tower"]["holds"] = {"oil": tower}
        document = {"travel": {"start": "quay"},
                    "rewards": [{"id": "fill", "label": "Fill the lamp",
                                 "cost": [{"resource": "oil", "amount": 2}],
                                 "gives": [_change("grit", 1)]}]}
        resources = _document({})["resources"] + [
            {"id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": 1, "owner": "location"}]
        return document, {"world": world, "resources": resources}

    def test_requirement_14_location_owned_resources(self):
        document, more = self.oil()
        table = self.table(document, **more)
        self.assertEqual((table.value("ada", "oil"), table.value("bo", "oil")), (1, 1))
        with self.refused(table):
            table.play("ada", "reward-fill")
        table.play("ada", "travel-quay-tower")
        self.assertEqual((table.value("ada", "oil"), table.value("bo", "oil")), (4, 1))
        table.play("ada", "reward-fill")
        self.assertEqual((table.value("ada", "oil"), table.value("bo", "oil")), (2, 1))
        # Whoever stands there finds what is left. Nobody carries it away.
        table.play("bo", "travel-quay-tower")
        self.assertEqual(table.value("bo", "oil"), 2)
        table.play("ada", "travel-tower-quay")
        self.assertEqual((table.value("ada", "oil"), table.value("ada", "coin")), (1, 3))
        self.replayed(table)
        self.reloaded(table)

    def test_requirement_14_object_owned_resources_and_independent_instances(self):
        table = self.table({"items": [{
            "id": "lamp", "label": "Lamp", "charges": 2, "starts": [{"who": "ada", "count": 2}, {"who": "bo"}],
            "used": {"label": "Burn oil", "gives": [{"do": "clock", "track": "tide", "by": 1}]}}]})

        def left(actor):
            return [row["charges"] for row in table.panel(actor)["journey"]["items"]]

        table.play("ada", "use-lamp")
        self.assertEqual((left("ada"), left("bo")), ([1, 2], [2]))
        table.play("bo", "use-lamp")
        table.play("bo", "use-lamp")
        self.assertEqual((left("ada"), left("bo")), ([1, 2], [0]))
        with self.refused(table):
            table.play("bo", "use-lamp")
        self.assertEqual(table.clock(), 3)
        self.reloaded(table)


class Requirement16(Clauses):
    SHEET = {"fields": [{"id": "nerve", "type": "number", "min": 0, "max": 6, "initial": 1},
                        {"id": "reach", "type": "number", "min": 0, "max": 6, "initial": 0}],
             "budget": 5, "loadout": 2}

    def sheeted(self, **more):
        resources = _document({})["resources"] + [
            {"id": name, "label": name.title(), "min": 0, "max": 6, "initial": 0, "owner": "personal",
             "sheet": {"field": name}} for name in ("nerve", "reach")]
        rewards = [{"id": name, "label": name, "check": _roll(5, name), "success": [_change("coin", 1)]}
                   for name in ("nerve", "reach")]
        scene = {"party": [{"id": "ada", "name": "Ada", "hp": 10, "fields": {"nerve": 3, "reach": 0}},
                           {"id": "bo", "name": "Bo", "hp": 10, "fields": {"nerve": 0, "reach": 3}}]}
        return {"journeys": {"rewards": rewards}, "resources": resources, "scene": scene,
                "profile": {"character": self.SHEET}, **more}

    def test_requirement_16_custom_character_schemas(self):
        table = self.table(rolls=[2, 2], **self.sheeted())
        self.assertEqual((table.value("ada", "nerve"), table.value("bo", "nerve")), (3, 0))
        self.assertTrue(self.won(table, "ada", "reward-nerve"))
        self.assertFalse(self.won(table, "bo", "reward-nerve"))
        self.assertEqual((table.value("ada", "coin"), table.value("bo", "coin")), (4, 3))
        self.reloaded(table)

    def test_requirement_16_fields_and_attributes(self):
        table = self.table(rolls=[2, 2], **self.sheeted())
        self.assertTrue(self.won(table, "bo", "reward-reach"), "each check reads its own field")
        self.assertFalse(self.won(table, "ada", "reward-reach"))
        changed = self.sheeted(name="stronger")
        changed["scene"]["party"][0]["fields"]["reach"] = 3
        other = self.table(rolls=[2, 1], **changed)
        self.assertTrue(self.won(other, "ada", "reward-reach"))
        self.assertFalse(self.won(other, "bo", "reward-nerve"))

    def test_requirement_16_tracks_and_face_grids(self):
        def book(index):
            notch = {"id": "notch", "label": "Notch the bone", "actor": "self", "player_action": True,
                     "inputs": [], "outputs": [], "cost": [{"resource": "coin", "amount": 1}],
                     "steps": [{"op": "face", "resource": "sun", "die": "bone", "index": index, "attribute": "sun"}]}
            return {"procedures": [notch], "dice": [{"id": "bone", "cap": 1, "faces": [{}, {"sun": 1}, {}]}],
                    "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 6, "initial": 0, "owner": "shared"},
                               {"id": "wound", "label": "Wound", "min": 0, "max": 3, "initial": 0, "owner": "personal"}],
                    "resources": _document({})["resources"] + [
                        {"id": "sun", "label": "Sun", "min": 0, "max": 9, "initial": 1, "owner": "personal"}]}

        hurt = {"rewards": [{"id": "bruise", "label": "Bruise", "gives": [{"do": "clock", "track": "wound", "by": 1}]}]}
        table = self.table(hurt, **book(0))
        table.play("ada", "notch")
        self.assertEqual((table.value("ada", "sun"), table.value("bo", "sun"), table.value("ada", "coin")), (2, 1, 2))
        with self.refused(table):
            table.play("ada", "notch")
        table.play("bo", "reward-bruise")
        marks = {actor: next(row["current"] for row in table.panel(actor)["tracks"] if row["id"] == "wound")
                 for actor in ("ada", "bo")}
        self.assertEqual((marks, table.clock()), ({"ada": 0, "bo": 1}, 0))
        self.reloaded(table)
        full = self.table(hurt, **book(1), name="full")
        with self.refused(full):
            full.play("ada", "notch")

    def test_requirement_16_proficiencies(self):
        resources = _document({})["resources"] + [
            {"id": "knots", "label": "Knots", "min": 0, "max": 5, "initial": 0, "owner": "personal"},
            {"id": "maps", "label": "Maps", "min": 0, "max": 5, "initial": 0, "owner": "personal"}]
        table = self.table({"rewards": [
            {"id": "train", "label": "Train", "cost": [{"resource": "coin", "amount": 1}], "gives": [_change("knots", 2)]},
            {"id": "tie", "label": "Tie", "check": _roll(5, "knots"), "success": [_change("store", 1)]},
            {"id": "chart", "label": "Chart", "check": _roll(5, "maps"), "success": [_change("store", 1)]},
        ]}, resources=resources, rolls=[3, 3, 3, 3])
        self.assertFalse(self.won(table, "ada", "reward-tie"))
        table.play("ada", "reward-train")
        self.assertTrue(self.won(table, "ada", "reward-tie"))
        self.assertFalse(self.won(table, "ada", "reward-chart"), "another skill is untouched")
        self.assertFalse(self.won(table, "bo", "reward-tie"), "another character did not train")

    def test_requirement_16_character_creation_budgets(self):
        ada = {"name": "Ada", "traits": ["Steady"], "nerve": 3, "reach": 2}
        profile = {"id": "field", "family": "blank", "character": self.SHEET}
        self.assertTrue(creation.check("field", ada, profile=profile)["ok"])
        sheeted = self.sheeted()
        self.publish(_document(sheeted["journeys"], resources=sheeted["resources"]), name="field", character=self.SHEET)
        over = creation.check("field", {**ada, "reach": 3}, profile=profile)
        self.assertEqual((over["ok"], over["issues"]), (False, ["Creation budget: 6 spent of 5."]))
        table = Table("field", scene={"party": [{"id": "ada", "name": "Ada", "hp": 10},
                                                {"id": "bo", "name": "Bo", "hp": 10}]})
        with self.refused(table):
            table.engine.choose_character("ada", "build", sheet={**ada, "reach": 3})
        table.engine.choose_character("ada", "build", sheet=ada)
        self.assertEqual((table.value("ada", "nerve"), table.value("bo", "nerve")), (3, 0))
        self.reloaded(table)
        looser = {**profile, "character": {**self.SHEET, "budget": 6}}
        self.assertTrue(creation.check("field", {**ada, "reach": 3}, profile=looser)["ok"])

    def test_requirement_16_progression_thresholds(self):
        def book(at):
            return {"rewards": [
                {"id": "deed", "label": "Do a deed", "gives": [{"do": "clock", "track": "tide", "by": 1}]},
                {"id": "level", "label": "Level", "limit": 1,
                 "needs": [{"is": "clock", "track": "tide", "at_least": at}],
                 "choose": [{"id": "a", "label": "Body", "gives": [_change("grit", 2)]},
                            {"id": "b", "label": "Purse", "gives": [_change("coin", 5)]}]}]}
        table = self.table(book(2))
        table.play("ada", "reward-deed")
        with self.refused(table):
            table.play("ada", "reward-level")
        table.play("ada", "reward-deed")
        table.play("ada", "reward-level", "Body")
        self.assertEqual((table.value("ada", "grit"), table.value("ada", "coin")), (8, 3))
        self.assertIsNone(table.offer("ada", "reward-level"), "a level is taken once")
        self.replayed(table)
        sooner = self.table(book(1), name="sooner")
        sooner.play("ada", "reward-deed")
        sooner.play("ada", "reward-level", "Purse")
        self.assertEqual((sooner.value("ada", "grit"), sooner.value("ada", "coin")), (6, 8))

    def test_requirement_16_loadout_limitations(self):
        def book(holds):
            return {"slots": [{"id": "hands", "label": "Hands", "holds": holds}],
                    "items": [{"id": "pike", "label": "Pike", "slot": "hands", "size": 2, "starts": [{}]},
                              {"id": "lamp", "label": "Lamp", "slot": "hands", "starts": [{}]}]}
        table = self.table(book(2))
        table.play("ada", "equip-pike")
        self.assertEqual(table.offer("ada", "equip-lamp")["blocked"], "Hands is full")
        with self.refused(table):
            table.play("ada", "equip-lamp")
        table.play("bo", "equip-lamp")
        roomier = self.table(book(3), name="roomier")
        roomier.play("ada", "equip-pike")
        roomier.play("ada", "equip-lamp")
        self.assertEqual(self.carried(roomier), [("Pike", True), ("Lamp", True)])

    def test_requirement_16_injuries_and_permanent_losses(self):
        table = self.table({
            "statuses": [{"id": "wet", "bonuses": [{"by": -1}]}],
            "tokens": [{"id": "scar", "label": "Scar", "bonuses": [{"by": -2}]}],
            "rewards": [{"id": "fall", "label": "Fall", "limit": 1, "gives": [
                            {"do": "token", "token": "scar", "by": 1},
                            {"do": "status", "status": "wet", "turns": 1}]},
                        {"id": "try", "label": "Try", "check": _roll(4), "success": [_change("store", 1)]}],
        }, rolls=[6, 6, 5, 5])
        table.play("ada", "reward-fall")
        self.assertFalse(self.won(table, "ada", "reward-try"), "both weigh on the first try")
        table.end_turn()
        self.assertEqual(table.panel("ada")["journey"].get("statuses", []), [])
        self.assertTrue(self.won(table, "ada", "reward-try"), "the injury has passed")
        self.assertFalse(self.won(table, "ada", "reward-try"), "the scar has not")
        self.assertTrue(self.won(table, "bo", "reward-try"))
        table.reload()
        self.assertEqual([row["label"] for row in table.panel("ada")["journey"]["tokens"]], ["Scar"])

    def test_requirement_16_reversible_conditions_and_cures(self):
        table = self.table({
            "statuses": [{"id": "wet", "each_turn": [_change("grit", -1)]}],
            "rewards": [{"id": "wade", "label": "Wade", "gives": [{"do": "status", "status": "wet"}]},
                        {"id": "dry", "label": "Dry off", "needs": [{"is": "status", "status": "wet"}],
                         "gives": [{"do": "status", "status": "wet", "remove": True}]}],
        })
        with self.refused(table):
            table.play("ada", "reward-dry")
        table.play("ada", "reward-wade")
        table.play("bo", "reward-wade")
        table.end_turn()
        table.play("ada", "reward-dry")
        table.end_turn()
        self.assertEqual((table.value("ada", "grit"), table.value("bo", "grit")), (5, 4))
        self.replayed(table)
        self.reloaded(table)

    def test_requirement_16_character_validation(self):
        good = {"name": "Ada", "traits": ["Steady"], "nerve": 2}
        self.publish(_document({"rewards": []}), character=self.SHEET, characters=[good])
        kept = systems.profile_for("book", book=True)
        self.assertEqual(kept["characters"][0]["nerve"], 2)
        for change, message in (({"nerve": 9}, "nerve is outside 0–6"), ({"traits": []}, "at least one trait"),
                                ({"gear": ["a", "b", "c"]}, "3 carried of 2")):
            with self.assertRaisesRegex(ValueError, message):
                systems.save_profile({**kept, "characters": [{**good, **change}]})
            self.assertEqual(systems.profile_for("book", book=True), kept)


class Requirement17(Clauses):
    def kit(self, **lamp):
        return {"slots": [{"id": "hands", "label": "Hands", "holds": 1, "swaps": True}],
                "items": [{"id": "lamp", "label": "Lamp", "slot": "hands", "starts": [{}], **lamp},
                          {"id": "hood", "label": "Hood", "slot": "hands", "starts": [{}]}]}

    def test_requirement_17_object_templates(self):
        table = self.table(self.kit(), kit={"items": {"lamp": {"name": "Storm lamp"}}})
        self.assertEqual(self.carried(table), [("Storm lamp", False), ("Hood", False)])
        self.assertEqual(self.carried(table, "bo"), self.carried(table))
        renamed = self.table(self.kit(), kit={"items": {"lamp": {"name": "Bell"}}}, name="renamed")
        renamed.play("ada", "equip-lamp")
        self.assertEqual(self.carried(renamed), [("Bell", True), ("Hood", False)])

    def test_requirement_17_independent_object_instances(self):
        table = self.table(self.kit(starts=[{"count": 2}]))
        table.play("ada", "equip-lamp")
        self.assertEqual(self.carried(table)[:2], [("Lamp", True), ("Lamp", False)])
        self.assertEqual(self.carried(table, "bo")[:2], [("Lamp", False), ("Lamp", False)])
        self.reloaded(table)

    def test_requirement_17_equipment_and_inventory(self):
        table = self.table({**self.kit(starts=[{"who": "ada", "worn": True}]),
                            "rewards": [{"id": "buy", "label": "Buy a lamp", "cost": [{"resource": "coin", "amount": 2}],
                                         "gives": [{"do": "gain", "item": "lamp"}]}]})
        self.assertEqual(self.carried(table), [("Lamp", True), ("Hood", False)])
        self.assertEqual(self.carried(table, "bo"), [("Hood", False)])
        table.play("bo", "reward-buy")
        self.assertEqual(self.carried(table, "bo"), [("Hood", False), ("Lamp", False)])
        with self.refused(table):
            table.play("bo", "reward-buy")

    def test_requirement_17_equip_stow_and_swap(self):
        table = self.table(self.kit())
        with self.refused(table):
            table.play("ada", "stow-lamp")
        table.play("ada", "equip-lamp")
        table.play("ada", "equip-hood")
        self.assertEqual(self.carried(table), [("Lamp", False), ("Hood", True)], "the hood took its place")
        table.play("ada", "stow-hood")
        self.assertEqual(self.carried(table), [("Lamp", False), ("Hood", False)])
        self.replayed(table)
        self.reloaded(table)

    def test_requirement_17_granted_actions(self):
        table = self.table(self.kit(grants=["signal"]))
        self.assertIsNone(table.offer("ada", "signal"))
        with self.refused(table):
            table.play("ada", "signal")
        table.play("ada", "equip-lamp")
        self.assertIsNone(table.offer("bo", "signal"))
        table.play("ada", "signal")
        self.assertEqual((table.value("ada", "store"), table.value("ada", "coin")), (6, 3))

    def test_requirement_17_passive_and_active_abilities(self):
        journeys = self.kit(bonuses=[{"by": 2}], used={"label": "Shine", "gives": [_change("store", 1)]})
        journeys["rewards"] = [{"id": "look", "label": "Look", "check": _roll(5), "success": [_change("coin", 1)]}]
        table = self.table(journeys, rolls=[3, 3, 3])
        self.assertFalse(self.won(table, "ada", "reward-look"))
        table.play("ada", "equip-lamp")
        self.assertTrue(self.won(table, "ada", "reward-look"), "worn, it helps without being used")
        self.assertFalse(self.won(table, "bo", "reward-look"))
        table.play("ada", "use-lamp")
        self.assertEqual(table.value("ada", "store"), 6)

    def test_requirement_17_costs_targeting_and_timing(self):
        journeys = self.kit(used={
            "label": "Warm someone", "cost": [{"resource": "coin", "amount": 2}],
            "needs": [{"is": "clock", "track": "tide", "at_least": 1}],
            "gives": [_change("grit", 2, who="target")]})
        journeys["beats"] = [{"id": "tick", "turns": 1, "gives": [{"do": "clock", "track": "tide", "by": 1}]}]
        table = self.table(journeys)
        table.play("ada", "equip-lamp")
        with self.refused(table):
            table.play("ada", "use-lamp", target="bo")
        table.end_turn()
        with self.refused(table):
            table.play("ada", "use-lamp", target="nobody")
        table.play("ada", "use-lamp", target="bo")
        self.assertEqual((table.value("bo", "grit"), table.value("ada", "grit"), table.value("ada", "coin")), (8, 6, 1))
        with self.refused(table):
            table.play("ada", "use-lamp", target="bo")

    def test_requirement_17_tags_and_conditional_interactions(self):
        def book(tag):
            made = self.kit(tags=[tag])
            made["rewards"] = [{"id": "signal", "label": "Signal ship", "gives": [_change("store", 1)],
                                "needs": [{"is": "tag", "tag": "Bright", "worn": True}]}]
            made["items"][1]["tags"] = ["Bright"]
            return made
        table = self.table(book("Bright"))
        with self.refused(table, "Equip something Bright first"):
            table.play("ada", "reward-signal")
        for item in ("lamp", "hood"):
            table.play("ada", f"equip-{item}")
            table.play("ada", "reward-signal")
        self.assertEqual(table.value("ada", "store"), 7, "the word is asked for, not the item")
        dull = self.table(book("Heavy"), name="dull")
        dull.play("ada", "equip-lamp")
        with self.refused(dull):
            dull.play("ada", "reward-signal")

    def test_requirement_17_ability_removal_and_revocation(self):
        journeys = self.kit(grants=["signal"])
        journeys["rewards"] = [
            {"id": "learn", "label": "Learn", "gives": [{"do": "grant", "ability": "signal"}]},
            {"id": "forget", "label": "Forget", "gives": [{"do": "grant", "ability": "signal", "remove": True}]},
            {"id": "drop", "label": "Drop", "gives": [{"do": "lose", "item": "lamp"}]}]
        table = self.table(journeys)
        table.play("ada", "equip-lamp")
        table.play("ada", "reward-learn")
        table.play("ada", "reward-forget")
        self.assertIsNotNone(table.offer("ada", "signal"), "the lamp still grants it")
        table.play("ada", "reward-drop")
        self.assertIsNone(table.offer("ada", "signal"))
        with self.refused(table):
            table.play("ada", "signal")
        table.play("bo", "reward-learn")
        self.assertIsNotNone(table.offer("bo", "signal"))
        self.replayed(table)

    def test_requirement_17_versioned_ability_definitions(self):
        used = {"label": "Shine", "gives": [_change("store", 1)]}
        table = self.table(self.kit(used=used))
        used["gives"][0]["by"] = 3
        self.publish(_document(self.kit(used=used)))
        table.reload()
        table.play("ada", "equip-lamp")
        table.play("ada", "use-lamp")
        self.assertEqual(table.value("ada", "store"), 6, "an open table keeps its version")
        fresh = Table("book")
        fresh.play("ada", "equip-lamp")
        fresh.play("ada", "use-lamp")
        self.assertEqual(fresh.value("ada", "store"), 8)


class Requirement19(Clauses):
    CARDS = [{"id": "spark", "label": "Spark", "icons": {"sun": 2}}, {"id": "wave", "label": "Wave", "icons": {}},
             {"id": "secret", "label": "Unspoken", "icons": {"sun": 1}}]

    def deck(self, *, zones=None, **cards):
        piles = {
            "deck": {"owner": "personal", "visibility": "owner", "initial": [],
                     "starts": {"ada": ["spark"] * 3 + ["wave"], "bo": ["secret"] * 4}},
            "hand": {"owner": "personal", "visibility": "owner", "initial": [], "opposed_icons": ["sun"]},
            "spent": {"owner": "personal", "visibility": "public", "initial": []},
            "row": {"initial": ["wave"]}, "supply": {"initial": ["wave", "wave"]}, **(zones or {})}
        return {"journeys": {"cards": {
                    "deals": [{"from": "deck", "to": "hand", "count": 2}], "face_down": ["deck", "supply"],
                    "draws": [{"id": "one", "label": "Draw", "from": "deck", "to": "hand", "count": 1}],
                    "commits": [{"id": "drop", "label": "Discard", "from": "hand", "to": "spent", "icon": "sun",
                                 "most": 1, "against": 0}], **cards}},
                "cards": self.CARDS, "zones": [{"id": key, **row} for key, row in piles.items()]}

    def pile(self, table, actor, name):
        return next(row for row in table.panel(actor)["zones"] if row["id"] == name)

    def held(self, table, actor, name):
        return [card["label"] for card in self.pile(table, actor, name).get("cards") or []]

    def test_requirement_19_deck_construction(self):
        table = self.table(**self.deck())
        self.assertEqual((self.held(table, "ada", "hand"), self.held(table, "bo", "hand")),
                         (["Spark", "Spark"], ["Unspoken", "Unspoken"]))
        self.assertEqual(self.pile(table, "ada", "deck")["count"], 2)
        built = self.deck()
        built["zones"][0]["starts"]["ada"] = ["wave", "spark"]
        other = self.table(**built, name="other")
        self.assertEqual(self.held(other, "ada", "hand"), ["Wave", "Spark"])
        self.assertEqual(self.held(other, "bo", "hand"), ["Unspoken", "Unspoken"])

    def test_requirement_19_hands_and_private_information(self):
        table = self.table(**self.deck())
        for _ in range(2):
            self.assertEqual(self.held(table, "bo", "hand"), ["Unspoken"] * 2)
            shown = json.dumps(table.panel("ada"))
            self.assertNotIn("Unspoken", shown)
            self.assertNotIn("secret", shown)
            table.reload()
        told = table.play("bo", "draw-one", command_id="same")
        again = table.play("bo", "draw-one", command_id="same")
        self.assertEqual(self.pile(table, "bo", "hand")["count"], 3)
        for result in (told, again):
            self.assertNotIn("secret", json.dumps(result.get("public") or {}))
        self.assertNotIn("secret", json.dumps(table.panel("ada")))

    def test_requirement_19_draw_and_discard(self):
        table = self.table(**self.deck())
        table.play("ada", "draw-one")
        self.assertEqual((self.pile(table, "ada", "hand")["count"], self.pile(table, "ada", "deck")["count"]), (3, 1))
        table.play("ada", "commit-drop", "Spark, 2 sun")
        self.assertEqual((self.held(table, "ada", "hand"), self.held(table, "ada", "spent")),
                         (["Spark", "Spark"], ["Spark"]))
        self.assertEqual(self.pile(table, "bo", "hand")["count"], 2)
        table.play("ada", "draw-one")
        with self.refused(table, "Deck is empty"):
            table.play("ada", "draw-one")
        self.replayed(table)

    def test_requirement_19_shuffle_and_reshuffle(self):
        many = {"zones": {"deck": {"owner": "personal", "visibility": "owner",
                                   "initial": ["spark", "wave", "secret"] * 4}}}
        hands = []
        for seed in (7, 7, 8, 9, 10):
            table = self.table(**self.deck(**many, shuffled=["deck"], deals=[{"from": "deck", "to": "hand", "count": 6}]),
                               seed=seed)
            hands.append(self.held(table, "ada", "hand"))
        self.assertEqual(hands[0], hands[1], "one seed deals one table")
        self.assertGreater(len({tuple(hand) for hand in hands}), 1)
        table = self.table(**self.deck(reshuffle={"deck": "spent"}), name="again")
        table.play("ada", "commit-drop", "Spark, 2 sun")
        for _ in range(3):
            table.play("ada", "draw-one")
        self.assertEqual((self.pile(table, "ada", "spent")["count"], self.pile(table, "ada", "hand")["count"]), (0, 4))
        self.replayed(table)

    def test_requirement_19_markets_and_purchasing(self):
        def stall(price):
            return {"markets": [{"id": "stall", "label": "Buy", "from": "row", "to": "spent", "pays": "coin",
                                 "prices": {"wave": price}, "refill": "supply"}]}
        table = self.table(**self.deck(**stall(2)))
        table.play("ada", "buy-stall", "Wave for 2 Coin")
        self.assertEqual((table.value("ada", "coin"), table.value("bo", "coin")), (1, 3))
        self.assertEqual((self.held(table, "ada", "spent"), self.held(table, "ada", "row")), (["Wave"], ["Wave"]))
        self.assertEqual(self.pile(table, "ada", "supply")["count"], 1)
        with self.refused(table):
            table.play("ada", "buy-stall")
        cheap = self.table(**self.deck(**stall(1)), name="cheap")
        cheap.play("ada", "buy-stall", "Wave for 1 Coin")
        self.assertEqual(cheap.value("ada", "coin"), 2)

    def test_requirement_19_zone_capacity(self):
        table = self.table(**self.deck(capacity={"hand": 3}))
        table.play("ada", "draw-one")
        self.assertEqual(table.offer("ada", "draw-one")["blocked"], "Hand is full")
        with self.refused(table):
            table.play("ada", "draw-one")
        self.assertEqual(table.offer("bo", "draw-one")["blocked"], "", "each hand is counted alone")
        wider = self.table(**self.deck(capacity={"hand": 4}), name="wider")
        wider.play("ada", "draw-one")
        wider.play("ada", "draw-one")
        self.assertEqual(self.pile(wider, "ada", "hand")["count"], 4)

    def test_requirement_19_transfers_and_ownership(self):
        table = self.table(**self.deck(passes=[{"id": "slip", "label": "Slip", "from": "hand", "to": "hand"}]))
        with self.refused(table):
            table.play("ada", "pass-slip", target="ada")
        table.play("ada", "pass-slip", "Spark", target="bo")
        self.assertEqual((self.held(table, "ada", "hand"), self.held(table, "bo", "hand")),
                         (["Spark"], ["Unspoken", "Unspoken", "Spark"]))
        self.assertNotIn("Unspoken", json.dumps(table.panel("ada")))
        self.replayed(table)
        self.reloaded(table)

    def test_requirement_19_reveal_and_conceal(self):
        table = self.table(**self.deck())
        self.assertNotIn("cards", self.pile(table, "bo", "deck"), "face down to its own owner")
        table.play("bo", "commit-drop", "Unspoken, 1 sun")
        shown = json.dumps([row for row in table.panel("ada")["zones"]])
        self.assertNotIn("Unspoken", shown, "a pile of bo's is bo's to show")
        self.assertEqual(self.held(table, "bo", "spent"), ["Unspoken"])
        opened = self.deck(draws=[{"id": "turn", "label": "Turn over", "from": "supply", "to": "row", "count": 1}])
        opened["zones"][4]["initial"] = ["secret", "wave"]
        other = self.table(**opened, name="opened")
        self.assertNotIn("Unspoken", json.dumps(other.panel("ada")))
        other.play("bo", "draw-turn")
        self.assertIn("Unspoken", self.held(other, "ada", "row"), "turned over for everyone")

    def test_requirement_19_token_placement_and_movement(self):
        table = self.table({
            "tokens": [{"id": "burn", "label": "Burn", "fades": 1, "each_turn": [_change("grit", -1)]}],
            "rewards": [{"id": "light", "label": "Light", "gives": [{"do": "token", "token": "burn", "by": 2}]}],
            "slots": [{"id": "hands", "label": "Hands"}],
            "items": [{"id": "tongs", "label": "Tongs", "slot": "hands", "starts": [{"worn": True}], "used": {
                "label": "Move an ember", "needs": [{"is": "token", "token": "burn", "at_least": 1}],
                "gives": [{"do": "token", "token": "burn", "by": -1},
                          {"do": "token", "token": "burn", "by": 1, "who": "target"}]}}]})

        def burning(actor):
            return [row["count"] for row in table.panel(actor)["journey"].get("tokens", [])]
        with self.refused(table):
            table.play("ada", "use-tongs", target="bo")
        table.play("ada", "reward-light")
        self.assertEqual((burning("ada"), burning("bo")), ([2], []))
        table.play("ada", "use-tongs", target="bo")
        self.assertEqual((burning("ada"), burning("bo")), ([1], [1]))
        table.end_turn()
        self.assertEqual((burning("ada"), burning("bo")), ([], []))
        self.assertEqual((table.value("ada", "grit"), table.value("bo", "grit")), (5, 5))
        self.replayed(table)

    def test_requirement_19_card_triggered_procedures(self):
        def book(card):
            return self.deck(triggers=[{"id": "splash", "card": card, "enters": "spent", "gives": [_change("store", 2)]}])
        table = self.table(**book("spark"))
        table.play("bo", "commit-drop", "Unspoken, 1 sun")
        self.assertEqual(table.value("ada", "store"), 5, "another card does not set it off")
        table.play("ada", "commit-drop", "Spark, 2 sun")
        self.assertEqual(table.value("ada", "store"), 7)
        any_card = self.table(**book(""), name="any")
        any_card.play("bo", "commit-drop", "Unspoken, 1 sun")
        self.assertEqual(any_card.value("ada", "store"), 7)


class Requirement20(Clauses):
    TICK = {"id": "tick", "turns": 1, "gives": [{"do": "clock", "track": "tide", "by": 1}]}

    def world(self, **way):
        return {"climates": {"storm": {"label": "Storm"}, "dry": {"label": "Dry"}}, "places": {
            "quay": {"name": "The quay", "climate": "dry", "connections": [{"to": "tower", **way}]},
            "tower": {"name": "The tower", "climate": "storm"}, "cellar": {"name": "The cellar"}}}

    def travel(self, way=None, **journeys):
        return {"journeys": {"travel": {"start": "quay"}, **journeys}, "world": self.world(**(way or {}))}

    def test_requirement_20_places_and_connections(self):
        table = self.table(**self.travel())
        table.play("ada", "travel-quay-tower")
        self.assertEqual((table.panel("ada")["journey"]["place"]["name"], table.panel("bo")["journey"]["place"]["name"]),
                         ("The tower", "The quay"))
        for nowhere in ("travel-quay-cellar", "travel-quay-tower"):
            with self.refused(table):
                table.play("ada", nowhere)
        table.play("ada", "travel-tower-quay")
        one_way = self.table(**self.travel({"directed": True}), name="one-way")
        one_way.play("ada", "travel-quay-tower")
        self.assertIsNone(one_way.offer("ada", "travel-tower-quay"))
        self.replayed(table)
        self.reloaded(table)

    def test_requirement_20_travel_requirements(self):
        way = {"cost": [{"resource": "coin", "amount": 2}], "needs": [{"is": "clock", "track": "tide", "at_least": 1}]}
        table = self.table(**self.travel(way, beats=[self.TICK]))
        with self.refused(table):
            table.play("ada", "travel-quay-tower")
        table.end_turn()
        table.play("ada", "travel-quay-tower")
        self.assertEqual((table.value("ada", "coin"), table.value("bo", "coin")), (1, 3))
        with self.refused(table):
            table.play("ada", "travel-tower-quay")

    def test_requirement_20_environmental_modifiers(self):
        listen = {"id": "listen", "label": "Listen", "check": _roll(5), "success": [_change("coin", 1)]}
        gale = {"id": "storm", "bonuses": [{"to": "reward-listen", "by": -2}]}
        look = {"id": "look", "label": "Look", "check": _roll(5), "success": [_change("coin", 1)]}
        table = self.table(**self.travel(climates=[gale], rewards=[listen, look]), rolls=[5, 5, 5, 5])
        self.assertTrue(self.won(table, "ada", "reward-listen"))
        table.play("ada", "travel-quay-tower")
        self.assertFalse(self.won(table, "ada", "reward-listen"))
        self.assertTrue(self.won(table, "ada", "reward-look"), "the gale drowns only listening")
        self.assertTrue(self.won(table, "bo", "reward-listen"), "bo is still on the quay")

    def test_requirement_20_climate_and_weather(self):
        table = self.table(**self.travel(
            climates=[{"id": "storm", "each_turn": [_change("grit", -1)]}],
            rewards=[{"id": "call", "label": "Call the storm", "gives": [{"do": "climate", "climate": "storm"}]}]))
        table.end_turn()
        self.assertEqual(table.value("ada", "grit"), 6)
        table.play("ada", "reward-call")
        self.assertEqual(table.panel("bo")["journey"]["climate"]["label"], "Storm")
        table.end_turn()
        self.assertEqual((table.value("ada", "grit"), table.value("bo", "grit"), table.value("ada", "coin")), (5, 5, 3))
        self.reloaded(table)

    def test_requirement_20_conditions_and_durations(self):
        def book(turns):
            return {"statuses": [{"id": "wet", "each_turn": [_change("grit", -1)]}],
                    "rewards": [{"id": "wade", "label": "Wade", "gives": [{"do": "status", "status": "wet", "turns": turns}]}]}
        for turns, grit in ((2, 4), (3, 3)):
            table = self.table(book(turns), name=f"wet-{turns}")
            table.play("ada", "reward-wade")
            for _ in range(4):
                table.end_turn()
                table.reload()
            self.assertEqual((table.value("ada", "grit"), table.value("bo", "grit")), (grit, 6))

    def test_requirement_20_clocks_and_thresholds(self):
        def book(at, resets):
            return {"beats": [self.TICK], "alarms": [{"id": "flood", "track": "tide", "at": at, "resets": resets,
                                                     "says": "Water.", "gives": [_change("store", -2)]}]}
        table = self.table(book(2, True))
        table.end_turn()
        self.assertEqual(table.value("ada", "store"), 5)
        rang = table.end_turn()
        self.assertEqual((table.value("ada", "store"), table.clock()), (3, 0))
        self.assertIn("Water.", json.dumps(rang))
        table.end_turn()
        table.end_turn()
        self.assertEqual(table.value("ada", "store"), 1, "it fills again")
        once = self.table(book(1, False), name="once")
        for _ in range(3):
            once.end_turn()
        self.assertEqual((once.value("ada", "store"), once.clock()), (3, 3), "it rings once")
        self.replayed(table)

    def test_requirement_20_preparatory_and_counted_actions(self):
        table = self.table({
            "tokens": [{"id": "aim", "label": "Aim"}],
            "rewards": [{"id": "steady", "label": "Steady", "gives": [{"do": "token", "token": "aim", "by": 1}]},
                        {"id": "loose", "label": "Loose", "limit": 1,
                         "needs": [{"is": "token", "token": "aim", "at_least": 2}],
                         "gives": [{"do": "token", "token": "aim", "by": -2}, _change("store", 3)]}]})
        table.play("ada", "reward-steady")
        with self.refused(table):
            table.play("ada", "reward-loose")
        table.play("ada", "reward-steady")
        table.reload()
        table.play("ada", "reward-loose")
        self.assertEqual((table.value("ada", "store"), table.panel("ada")["journey"].get("tokens", [])), (8, []))
        self.assertIsNone(table.offer("ada", "reward-loose"), "counted once")

    def test_requirement_20_scheduled_events(self):
        table = self.table({"beats": [
            {"id": "boat", "label": "Boat", "turns": 2, "gives": [_change("store", 1)]},
            {"id": "bell", "label": "Bell", "turns": 3, "once": True, "gives": [_change("coin", 2, who="party")]}]})
        seen = []
        for _ in range(6):
            table.end_turn()
            table.reload()
            seen.append((table.value("ada", "store"), table.value("bo", "coin")))
        self.assertEqual(seen, [(5, 3), (6, 3), (6, 5), (7, 5), (7, 5), (8, 5)])
        self.replayed(table)

    TABLE = {"id": "finds", "label": "Finds", "dice": {"count": 1, "sides": 4}, "rows": [
        {"from": 1, "to": 3, "label": "Coins", "gives": [_change("coin", 2)]},
        {"from": 4, "to": 4, "label": "The word", "gives": [{"do": "learn", "fact": "gate-word"}]}]}
    FORAGE = {"id": "forage", "label": "Forage", "gives": [{"do": "table", "table": "finds"}]}

    def test_requirement_20_random_tables(self):
        table = self.table({"tables": [self.TABLE], "rewards": [self.FORAGE]}, rolls=[3, 1])
        table.play("ada", "reward-forage")
        table.play("bo", "reward-forage")
        self.assertEqual((table.value("ada", "coin"), table.value("bo", "coin")), (5, 5))
        gap = deepcopy(self.TABLE)
        gap["rows"][0]["to"] = 2
        with self.assertRaises(Exception):
            self.publish(_document({"tables": [gap], "rewards": [self.FORAGE]}), name="gap")
        seeded = self.table({"tables": [self.TABLE], "rewards": [self.FORAGE]}, name="seeded")
        for _ in range(4):
            seeded.play("ada", "reward-forage")
        self.replayed(seeded)

    def test_requirement_20_table_result_consumers(self):
        way = {"needs": [{"is": "fact", "fact": "gate-word"}]}
        table = self.table(**self.travel(way, tables=[self.TABLE], rewards=[self.FORAGE]), rolls=[1, 4])
        table.play("ada", "reward-forage")
        with self.refused(table):
            table.play("ada", "travel-quay-tower")
        table.play("ada", "reward-forage")
        table.play("ada", "travel-quay-tower")
        self.assertEqual((table.value("ada", "coin"), table.panel("ada")["journey"]["place"]["name"]), (5, "The tower"))
        with self.refused(table):
            table.play("bo", "travel-quay-tower")


del Seated, Clauses
