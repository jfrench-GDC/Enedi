"""Live play of blank books that author travel, growth, talk, world, kit, fights and cards.

Each table is saved, pinned, played, refused, reloaded and replayed. Python
gameplay is switched off throughout. No book here is a catalogue book, and no
test reads a mechanic out of a name.
"""

import json
import tempfile
import unittest
from contextlib import contextmanager
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedures, systems
from dmcore.contract import compile_profile
from dmcore.engine import Engine, EngineError
from dmcore.procedure_play import panel
from dmcore.scenario import Scenario
from dmcore.playtest_stats import replay_playthrough
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests._util import FakeRoller


def _document(journeys, **sections):
    return {
        "version": 1, "revision": "1",
        "resources": [
            {"id": "coin", "label": "Coin", "min": 0, "max": 20, "initial": 3, "owner": "personal"},
            {"id": "grit", "label": "Grit", "min": 0, "max": 10, "initial": 6, "owner": "personal"},
            {"id": "store", "label": "Store", "min": 0, "max": 20, "initial": 5, "owner": "shared"},
        ],
        "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 6, "initial": 0}],
        "conditions": [{"id": "wet", "label": "Wet"}],
        "facts": [{"id": "gate-word", "label": "The word at the gate", "type": "fact"}],
        "procedures": [{
            "id": "signal", "label": "Signal", "actor": "self", "player_action": True,
            "inputs": [], "outputs": [],
            "steps": [{"op": "adjust", "resource": "store", "amount": {"lit": 1}}],
        }],
        "journeys": {"version": 1, **journeys},
        **sections,
    }


WORLD = {
    "climates": {"storm": {"label": "Storm"}},
    "places": {
        "quay": {"name": "The quay", "connections": [
            {"to": "tower", "label": "Climb the stair",
             "cost": [{"resource": "coin", "amount": 2}],
             "needs": [{"is": "fact", "fact": "gate-word"}]},
        ]},
        "tower": {"name": "The tower", "climate": "storm",
                  "enter": [{"do": "clock", "track": "tide", "by": 2}]},
    },
}


class Table:
    """One seated campaign from a saved book."""

    def __init__(self, ruleset, *, rolls=None, scene=None, seed=7):
        self.store = StateStore(enable_mirror=False)
        self.scene = {
            "id": ruleset + "-scene", "title": "Table", "ruleset": ruleset,
            "starting_location": "quay",
            "locations": [{"id": "quay", "name": "The quay", "exits": ["tower"]},
                          {"id": "tower", "name": "The tower", "exits": ["quay"]}],
            "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
            "npcs": [{"id": "keeper", "name": "Someone", "location": "quay"}],
            "facts": [{"id": "gate-word", "text": "The word is ash."}],
            **(scene or {}),
        }
        built = Scenario.from_dict(self.scene).build_campaign(ruleset + "-table", seed=seed)
        built.seed = seed
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            self.scene["id"], self.scene, source="play")
        self.store.create_campaign(built)
        # Without forced faces the campaign's own seeded roller plays.
        roller = None if rolls is None else FakeRoller(list(rolls))
        self.engine = Engine(built, store=self.store, roller=roller)
        self.count = 0

    def reload(self):
        self.engine = Engine(self.store.load_campaign(self.engine.campaign.id), store=self.store)
        return self

    def panel(self, actor):
        return panel(self.engine, self.engine.campaign.entities[actor])

    def offer(self, actor, action):
        return next((row for row in self.panel(actor)["actions"] if row["id"] == action), None)

    def value(self, actor, resource):
        return next(row["current"] for row in self.panel(actor)["resources"] if row["id"] == resource)

    def clock(self, track="tide"):
        return next(row["current"] for row in self.panel("ada")["tracks"] if row["id"] == track)

    def play(self, actor, action, *answers, target=None, command_id=None):
        self.count += 1
        spec = {"type": "kernel_action", "actor": actor, "action": action,
                "command_id": command_id or f"c{self.count}"}
        if target:
            spec["target"] = target
        result = execute_action(spec, self.engine)
        for answer in answers:
            # The choice is offered by its label. A pause is saved before it is answered.
            # A question that asks for words is offered with the most it takes.
            row = next(row for row in self.panel(actor)["actions"] if row["label"] == answer or row.get("write"))
            self.count += 1
            said = {"text": answer} if row.get("write") else {}
            result = execute_action({"type": "kernel_action", "actor": actor, "action": row["id"],
                                     "command_id": f"c{self.count}", **said}, self.engine)
        return result

    def end_turn(self):
        return self.play("ada", "end-turn")


class Seated(unittest.TestCase):
    """A published book at a live table, with Python gameplay switched off."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        for context in (
            patch.object(systems, "OVERLAY_DIR", Path(folder.name)),
            patch.object(procedures.Runner, "start", side_effect=AssertionError("python judged")),
            core_bridge.python_gameplay_disabled(),
        ):
            context.__enter__()
            self.addCleanup(context.__exit__, None, None, None)

    def publish(self, document, *, world=None, kit=None, name="book", **profile):
        systems.save_profile({
            "id": name, "name": name, "family": "blank", "procedures": document,
            "procedures_intent": "replace", "world": world or {}, "kit": kit or {}, **profile,
        })
        # A second save of what the first returned changes nothing.
        saved = systems.profile_for(name, book=True)
        systems.save_profile(saved)
        again = systems.profile_for(name, book=True)
        self.assertEqual(again["procedures"], saved["procedures"])
        compiled = compile_profile(again)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        return name

    @contextmanager
    def refused(self, table, reason=None):
        before = table.engine.campaign.state_signature()
        with self.assertRaises(EngineError) as caught:
            yield
        self.assertEqual(table.engine.campaign.state_signature(), before)
        if reason:
            self.assertEqual(str(caught.exception), reason)

    def replayed(self, table):
        report = replay_playthrough(table.store, table.engine.campaign.id)
        self.assertTrue(report["ok"], report)


class Journeys(Seated):
    def travelling(self):
        return _document({
            "travel": {"start": "quay"},
            "climates": [{"id": "storm", "each_turn": [{"do": "change", "resource": "grit", "by": -1}]}],
            "topics": [{"id": "ask", "label": "Ask", "person": "keeper", "limit": 1,
                        "gives": [{"do": "learn", "fact": "gate-word"}], "says": "Ash."}],
        })

    def test_talk_opens_a_way_and_the_place_is_kept(self):
        table = Table(self.publish(self.travelling(), world=WORLD))
        self.assertEqual(table.offer("ada", "travel-quay-tower")["blocked"], "You have not learned enough yet")
        with self.refused(table):
            table.play("ada", "travel-quay-tower")
        said = table.play("ada", "talk-ask")
        self.assertEqual(said["says"], ["Ash."])
        self.assertNotEqual(table.offer("bo", "travel-quay-tower")["blocked"], "")
        moved = table.play("ada", "travel-quay-tower", command_id="walk")
        self.assertEqual(moved["outcome"]["id"], "resolved")
        self.assertEqual((table.value("ada", "coin"), table.value("bo", "coin")), (1, 3))
        self.assertEqual(table.clock(), 2)
        self.assertEqual(table.engine.campaign.entities["ada"].data["location"], "tower")
        self.assertIsNone(table.offer("ada", "talk-ask"), "nobody to ask here")
        # A retried command is the same command.
        before = table.engine.campaign.state_signature()
        table.play("ada", "travel-quay-tower", command_id="walk")
        self.assertEqual(table.engine.campaign.state_signature(), before)
        table.end_turn()
        self.assertEqual((table.value("ada", "grit"), table.value("bo", "grit")), (5, 6))
        shown = table.panel("ada")
        self.replayed(table)
        table.reload()
        self.assertEqual(table.panel("ada"), shown)
        self.assertEqual(shown["journey"]["climate"], {"id": "storm", "label": "Storm"})

    def test_an_open_table_keeps_the_book_it_was_opened_with(self):
        name = self.publish(self.travelling(), world=WORLD)
        table = Table(name)
        changed = deepcopy(WORLD)
        changed["places"]["quay"]["connections"][0]["cost"][0]["amount"] = 1
        self.publish(self.travelling(), world=changed, name=name)
        table.reload()
        table.play("ada", "talk-ask")
        table.play("ada", "travel-quay-tower")
        self.assertEqual(table.value("ada", "coin"), 1)
        fresh = Table(name)
        fresh.play("ada", "talk-ask")
        fresh.play("ada", "travel-quay-tower")
        self.assertEqual(fresh.value("ada", "coin"), 2)

    def test_growth_is_chosen_claimed_and_saved(self):
        table = Table(self.publish(_document({"rewards": [{
            "id": "second", "label": "Second circle", "limit": 1,
            "needs": [{"is": "clock", "track": "tide", "at_least": 1}],
            "gives": [{"do": "grant", "ability": "signal"}],
            "choose": [{"id": "a", "label": "Body", "gives": [{"do": "change", "resource": "grit", "by": 2}]},
                       {"id": "b", "label": "Purse", "gives": [{"do": "change", "resource": "coin", "by": 4}]}],
        }], "beats": [{"id": "tick", "turns": 1, "gives": [{"do": "clock", "track": "tide", "by": 1}]}]})))
        self.assertIsNone(table.offer("ada", "signal"))
        with self.refused(table):
            table.play("ada", "signal")
        with self.refused(table):
            table.play("ada", "reward-second")
        table.end_turn()
        table.play("ada", "reward-second", "Purse")
        self.assertEqual((table.value("ada", "coin"), table.value("ada", "grit")), (7, 6))
        table.reload()
        self.assertIsNone(table.offer("ada", "reward-second"))
        self.assertIsNotNone(table.offer("bo", "reward-second"))
        table.play("ada", "signal")
        self.assertEqual(table.value("bo", "store"), 6)

    def fighting(self):
        kit = {"items": {"hook": {"name": "Boat hook"}}, "enemies": {"eel": {"name": "Harbour eel"}}}
        document = _document({
            "slots": [{"id": "hands", "label": "Hands", "holds": 1}],
            "items": [{"id": "hook", "slot": "hands", "starts": [{"who": "ada"}]}],
            "fight": {
                "attacks": [{"id": "gaff", "label": "Gaff", "weapon": "hook",
                             "check": {"dice": {"count": 1, "sides": 6}, "against": 3},
                             "harm": {"resource": "grit", "amount": 1, "dice": {"count": 1, "sides": 4}}}],
                "defences": [{"id": "duck", "label": "Duck", "avoids": True,
                              "cost": [{"resource": "coin", "amount": 1}]}],
                "foes": [{"id": "eel", "health": "grit", "starts": {"grit": 5},
                          "moves": [{"id": "lash", "label": "Lash", "copies": 1,
                                     "harm": {"resource": "grit", "amount": 2}}]}],
            },
        })
        scene = {"encounters": [{"id": "ambush", "name": "Ambush", "location": "quay", "enemies": [
            {"id": "beast", "name": "Thing", "template_id": "eel", "hp": 5}]}]}
        return document, kit, scene

    def test_kit_and_a_fight_survive_a_pause_and_a_reload(self):
        document, kit, scene = self.fighting()
        table = Table(self.publish(document, kit=kit), scene=scene, rolls=[4, 3])
        self.assertEqual(table.panel("ada")["journey"]["items"][0]["label"], "Boat hook")
        self.assertIsNone(table.offer("ada", "attack-gaff"), "it is packed away")
        table.play("ada", "equip-hook")
        table.play("ada", "attack-gaff", target="beast")
        self.assertEqual(table.panel("ada")["journey"]["foes"][0]["health"]["current"], 1)
        with self.refused(table, "A foe has not acted yet"):
            table.end_turn()
        table.play("bo", "foe-turn")
        shown = table.panel("bo")
        table.reload()
        self.assertEqual(table.panel("bo"), shown, "the open defence is still open")
        with self.refused(table):
            table.play("ada", "stow-hook")
        duck = next(row for row in shown["actions"] if row["label"].startswith("Duck"))
        table.play("bo", duck["id"])
        self.assertEqual((table.value("bo", "grit"), table.value("bo", "coin")), (6, 2))
        table.end_turn()
        table.play("ada", "foe-turn", "Take it")
        self.assertEqual(table.value("ada", "grit"), 4)

    def test_a_fight_with_the_campaign_dice_replays(self):
        document, kit, scene = self.fighting()
        table = Table(self.publish(document, kit=kit), scene=scene)
        table.play("ada", "equip-hook")
        for _ in range(4):
            if not table.panel("ada")["journey"].get("foes"):
                break
            table.play("ada", "attack-gaff", target="beast")
            for actor in ("ada", "bo"):
                if table.offer(actor, "foe-turn"):
                    table.play(actor, "foe-turn", "Take it")
            table.end_turn()
            table.reload()
        self.replayed(table)

    def carded(self):
        return _document({"cards": {
            "shuffled": ["deck"],
            "deals": [{"from": "deck", "to": "hand", "count": 2}, {"from": "supply", "to": "row", "count": 1}],
            "face_down": ["deck", "supply"],
            "markets": [{"id": "stall", "label": "Buy", "from": "row", "to": "spent", "pays": "coin",
                         "prices": {"wave": 2}, "refill": "supply"}],
            "commits": [{"id": "face", "label": "Face them", "from": "hand", "to": "spent", "icon": "sun",
                         "most": 1, "opposes": "hand",
                         "success": [{"do": "change", "resource": "store", "by": 1}]}],
        }}, presents={"studio_piles": {"hand": "Hand", "row": "The stalls"}}, cards=[
            {"id": "spark", "label": "Spark", "icons": {"sun": 2}},
            {"id": "wave", "label": "Wave", "icons": {}},
            {"id": "secret", "label": "Unspoken", "icons": {"sun": 1}},
        ], zones=[
            {"id": "deck", "owner": "personal", "visibility": "owner",
             "initial": ["spark", "spark"], "starts": {"bo": ["secret"]}},
            {"id": "hand", "owner": "personal", "visibility": "owner",
             "initial": [], "opposed_icons": ["sun"]},
            {"id": "spent", "owner": "personal", "visibility": "public", "initial": []},
            {"id": "row", "initial": []},
            {"id": "supply", "initial": ["wave", "wave"]},
        ])

    def test_two_seats_play_cards_and_neither_sees_the_other_hand(self):
        table = Table(self.publish(self.carded()))
        self.assertIn("Unspoken", json.dumps(table.panel("bo")))
        for _ in range(2):
            self.assertNotIn("Unspoken", json.dumps(table.panel("ada")))
            self.assertNotIn("secret", json.dumps(table.panel("ada")))
            table.reload()
        self.assertEqual([row.get("label") for row in table.panel("ada")["zones"] if row["id"] in ("hand", "row")],
                         ["Hand", "The stalls"])
        # Trying the book out opens on the hand the live seat holds.
        document = table.engine.campaign.runtime["document"]
        people = [{"id": row.id, "name": row.name, "kind": row.kind, "location": "quay"}
                  for row in table.engine.campaign.entities.values() if row.kind != "location"]
        tried = core_bridge.journeys("try", document, {"people": people, "seed": "7"})
        for actor in ("ada", "bo"):
            for key in ("zones", "actions", "resources", "tracks", "journey"):
                self.assertEqual(tried[actor][key], table.panel(actor)[key], key)
        table.play("ada", "buy-stall", "Wave for 2 Coin")
        self.assertEqual(table.value("ada", "coin"), 1)
        out = table.play("ada", "commit-face", "Spark, 2 sun", target="bo", command_id="commit")
        self.assertEqual(out["outcome"]["id"], "success")
        self.assertEqual(table.value("bo", "store"), 6)
        self.assertNotIn("secret", json.dumps(out))
        again = table.play("ada", "commit-face", target="bo", command_id="commit")
        self.assertNotIn("secret", json.dumps(again))
        self.assertEqual(table.value("bo", "store"), 6)
        self.replayed(table)

    def test_a_blank_book_saves_no_numbers_its_author_did_not_write(self):
        self.publish(_document({}), name="bare")
        bare = systems.profile_for("bare")
        self.assertEqual((bare["attributes"], bare["rules"], bare["sanity"]), ([], {}, False))
        self.publish(_document({}), name="named", rules={"abilities": ["Nerve"], "calm": 4})
        self.assertEqual(systems.profile_for("named")["attributes"], ["Nerve"])
        self.assertEqual(systems.profile_for("named")["rules"]["calm"], 4)

    def test_a_broken_journey_names_its_control(self):
        document = self.travelling()
        document["journeys"]["topics"][0]["gives"][0]["fact"] = "gone"
        with self.assertRaises(procedures.ProcedureError) as caught:
            systems._studio_document(document, {"world": WORLD})
        found = caught.exception.diagnostics[0]
        self.assertTrue(found["path"].startswith("journeys.topics.0"), found)
        self.assertTrue(found["repair"])


def _piles(**opening):
    """A deck, a hand and a discard for each character."""
    return {
        "cards": [{"id": one, "label": one.title(), "icons": {}} for one in ("one", "two", "three", "gift")],
        "zones": [
            {"id": "deck", "owner": "personal", "visibility": "owner", "initial": ["one", "two", "three"]},
            {"id": "hand", "owner": "personal", "visibility": "owner", "initial": [], **opening},
            {"id": "spent", "owner": "personal", "visibility": "public", "initial": []},
        ],
    }


class WhoItHappensTo(Seated):
    """An effect reaches the character it names, and a turn can always end."""

    fighting = Journeys.fighting

    def held(self, table, actor):
        return next(row["count"] for row in table.panel(actor)["zones"] if row["id"] == "hand")

    def test_nobody_waits_on_a_foe_that_only_the_dead_face(self):
        document, kit, scene = self.fighting()
        table = Table(self.publish(document, kit=kit), scene=scene)
        people = table.engine.campaign.entities
        people["bo"].data["location"] = "tower"
        with self.refused(table, "A foe has not acted yet"):
            table.play("bo", "end-turn")
        people["ada"].data["hp"] = 0
        self.assertFalse(people["ada"].alive())
        self.assertEqual(table.offer("bo", "end-turn")["blocked"], "")
        table.play("bo", "end-turn")

    def test_a_card_that_draws_on_arrival_draws_for_whoever_receives_it(self):
        document = _document({"cards": {
            "passes": [{"id": "hand-over", "label": "Hand over", "from": "hand", "to": "hand"}],
            "triggers": [{"id": "welcome", "card": "gift", "enters": "hand",
                          "gives": [{"do": "draw", "from": "deck", "to": "hand", "count": 1}]}],
        }}, **_piles(starts={"ada": ["gift"]}))
        table = Table(self.publish(document))
        table.play("ada", "pass-hand-over", "Gift", target="bo")
        self.assertEqual((self.held(table, "ada"), self.held(table, "bo")), (0, 2))
        self.replayed(table)

    def test_a_personal_clock_draws_for_its_own_character(self):
        document = _document({
            "cards": {},
            "beats": [{"id": "dawn", "turns": 1, "gives": [{"do": "clock", "track": "hunger", "by": 1}]}],
            "alarms": [{"id": "fed", "track": "hunger", "at": 1,
                        "gives": [{"do": "draw", "from": "deck", "to": "hand", "count": 1}]}],
        }, **_piles())
        document["tracks"].append(
            {"id": "hunger", "label": "Hunger", "min": 0, "max": 4, "initial": 0, "owner": "personal"})
        table = Table(self.publish(document))
        table.end_turn()
        self.assertEqual((self.held(table, "ada"), self.held(table, "bo")), (1, 1))
        self.assertFalse([key for key in table.engine.campaign.procedure_state["zones"]
                          if key.startswith("table/")])
        self.replayed(table)

    def test_a_foe_shows_its_health_only_when_the_author_made_it_public(self):
        for visibility, shown in (("public", True), ("owner", False), ("gm", False)):
            with self.subTest(visibility=visibility):
                document, kit, scene = self.fighting()
                document["resources"].append({
                    "id": "vigor", "label": "Vigor", "min": 0, "max": 50, "initial": 9,
                    "owner": "personal", "visibility": visibility})
                document["journeys"]["fight"]["foes"][0].update(health="vigor", starts={"vigor": 37})
                document["journeys"]["fight"]["attacks"][0]["harm"]["resource"] = "vigor"
                table = Table(self.publish(document, kit=kit, name=visibility), scene=scene)
                for actor in ("ada", "bo"):
                    panel = table.panel(actor)
                    foe = panel["journey"]["foes"][0]
                    self.assertEqual((foe["name"], foe["down"]), ("Thing", False))
                    self.assertEqual("health" in foe, shown)
                    self.assertEqual("37" in json.dumps(panel), shown)

    def test_an_opposed_topic_is_rolled_against_the_person_asked(self):
        document = _document({"topics": [
            {"id": "press", "label": "Press", "person": "keeper",
             "boost": {"resource": "coin", "max": 1},
             "check": {"dice": {"count": 1, "sides": 6}, "against": -2, "opposed": "grit"},
             "success": [{"do": "change", "resource": "store", "by": 1}]},
            {"id": "tire", "label": "Tire", "person": "keeper",
             "gives": [{"do": "change", "resource": "grit", "by": -2, "who": "target"}]},
        ]})
        table = Table(self.publish(document), rolls=[3, 3])
        offer = table.offer("ada", "talk-press")
        self.assertEqual((offer["target"], offer["targets"], offer["blocked"]), ("self", [], ""))
        with self.refused(table, "This action targets yourself"):
            table.play("ada", "talk-press", target="bo")
        # The keeper starts at 6, so 4 is needed until the keeper tires.
        self.assertFalse(table.play("ada", "talk-press", "Spend nothing")["outputs"]["success"])
        table.play("ada", "talk-tire")
        self.assertTrue(table.play("ada", "talk-press", "Spend nothing")["outputs"]["success"])
        self.assertEqual((table.value("ada", "grit"), table.value("bo", "grit")), (6, 6))

    def test_a_refund_returns_the_cost_and_not_the_points_spent_on_the_roll(self):
        document = _document({"rewards": [{
            "id": "pray", "label": "Pray", "boost": {"resource": "grit", "max": 3},
            "check": {"dice": {"count": 1, "sides": 6}, "against": 30},
            "cost": [{"resource": "grit", "amount": 1, "refund": True}],
            "success": [{"do": "change", "resource": "coin", "by": 1}],
        }]})
        table = Table(self.publish(document), rolls=[1, 1])
        table.play("ada", "reward-pray", "Spend nothing")
        self.assertEqual(table.value("ada", "grit"), 6)
        table.play("ada", "reward-pray", "Spend 2")
        self.assertEqual(table.value("ada", "grit"), 4)

    def found(self, document):
        try:
            self.publish(document)
        except procedures.ProcedureError as error:
            return [row["path"] for row in error.diagnostics]
        return []

    def test_clocks_that_fill_each_other_forever_are_refused_before_play(self):
        def clocks(*alarms, owner="shared"):
            document = _document({"alarms": [
                {"id": f"a{index}", "track": track, "at": at, "resets": True,
                 "gives": [{"do": "clock", "track": moves, "by": by}]}
                for index, (track, at, moves, by) in enumerate(alarms)]})
            document["tracks"].append(
                {"id": "moon", "label": "Moon", "min": 0, "max": 6, "initial": 0, "owner": owner})
            return document

        self.assertEqual(self.found(clocks(("tide", 1, "tide", 1))), ["journeys.alarms.0"])
        self.assertEqual(
            self.found(clocks(("tide", 2, "moon", 3), ("moon", 3, "tide", 2))), ["journeys.alarms.0"])
        # Two characters filling the table's clock together also never stop.
        self.assertEqual(
            self.found(clocks(("tide", 2, "moon", 1), ("moon", 1, "tide", 1), owner="personal")),
            ["journeys.alarms.0"])
        # A clock that starts partly full again is ordinary.
        self.assertEqual(self.found(clocks(("tide", 3, "tide", 1))), [])
        self.assertEqual(self.found(clocks(("tide", 2, "moon", 1), ("moon", 3, "tide", 1))), [])

    def test_a_deck_may_be_drawn_to_its_end_but_not_round_and_round(self):
        def arrivals(*gives, **cards):
            return _document({"cards": {"triggers": [
                {"id": "more", "enters": "hand", "gives": [
                    {"do": "draw", "from": start, "to": end, "count": 1} for start, end in gives]},
            ], "draws": [{"id": "dig", "label": "Dig", "from": "deck", "to": "hand"}], **cards}}, **_piles())

        looping = arrivals(("deck", "hand"), ("hand", "spent"), reshuffle={"deck": "spent"})
        self.assertEqual(self.found(looping), ["journeys.cards.triggers.0"])
        document = arrivals(("deck", "hand"))
        document["zones"][0]["initial"] = ["one"] * 60
        table = Table(self.publish(document))
        table.play("ada", "draw-dig")
        self.assertEqual(self.held(table, "ada"), 60)


if __name__ == "__main__":
    unittest.main()
