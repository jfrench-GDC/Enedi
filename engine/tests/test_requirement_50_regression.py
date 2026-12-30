"""Requirement 50. CP-01 to CP-09 on installed projects.

Three original books (a dice game, a deck game and a joint crossing) and the
shipped Dicebound dock. Every table runs with Python gameplay off.
"""

import unittest
from contextlib import contextmanager
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import yaml

from dmcore import core_bridge, dicebound_play, systems
from dmcore.dice import normalise_face, proficiency_from_dice
from dmcore.engine import Engine, EngineError, ReactionError, UnaffordableError
from dmcore.scenario import Scenario, load_scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from dmcore.wave3_play import DOCUMENTS
from tests._m2_projects import published, refused_publication, seed_for
from tests._m2_regression_books import PARTS, SCENE, SECRET, project
from tests._util import FakeRoller, signature
from tests.test_dicebound import townsman_here, warp


def cases(*choices):
    """Each original book, once for every authored choice."""
    return [(name, PARTS[name], choice) for name in PARTS for choice in choices or ({},)]


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class Requirement50(unittest.TestCase):
    @contextmanager
    def table(self, name, choice, seed=1):
        with self.subTest(book=name, **choice), published(
            project(name, **choice), seed=seed, scene=SCENE,
        ) as table:
            yield table

    def test_requirement_50_cp01_difficulty_changes_outcome_reward_and_next_action(self):
        # One seed and one line of play. Only the authored difficulty differs.
        for name, n, choice in cases({"difficulty": 2}, {"difficulty": 5}):
            with self.table(name, choice, seed=seed_for(4, sides=6)) as table:
                if name == "almanac":
                    table.play("draw-card")
                    self.assertEqual(table.zone("hand"), ["comet"])
                table.play(n["work"])
                if name == "causeway":
                    table.play(n["work"], "bo")
                won = choice["difficulty"] == 2
                seat = "bo" if name == "causeway" else "ada"
                self.assertEqual(table.balance(n["reward"], seat), int(won))
                self.assertEqual(n["onward"] in table.offers(seat), won)
                if won:
                    table.play(n["onward"], seat)
                    self.assertEqual(table.balance(n["charted"], seat), 1)
                else:
                    table.refuse(n["onward"], seat)
                table.proof()

    def test_requirement_50_cp02_an_edited_face_changes_proficiency_and_spending(self):
        for name, n, choice in cases():
            with self.table(name, choice) as table:
                table.play(n["gather"])
                self.assertNotIn(n["spend"], table.offers())
                table.play(n["train"])
                self.assertEqual((table.balance(n["skill"]), table.balance(n["skill"], "bo")), (2, 0))
                table.play(n["gather"])
                self.assertIn(n["spend"], table.offers())
                table.play(n["spend"], target="bo")
                self.assertNotIn(n["spend"], table.offers())
                # The other seat's dice keep their blank faces.
                table.play(n["gather"], "bo")
                self.assertNotIn(n["spend"], table.offers("bo"))
                table.proof()

    def test_requirement_50_cp03_reaction_allowance_changes_the_responses(self):
        for name, n, choice in cases({"allowance": 0}, {"allowance": 1}, {"allowance": 2}):
            with self.table(name, choice) as table:
                left = choice["allowance"]
                for _ in range(3):
                    table.play(n["press"])
                    self.assertEqual(set(table.answers()), {"Respond", "Pass"} if left else {"Pass"})
                    table.reload()
                    table.answer("Respond" if left else "Pass")
                    left = max(0, left - 1)
                self.assertEqual(table.balance(n["harm"]), 2 * (3 - choice["allowance"]))
                table.proof()

    def test_requirement_50_cp04_equipment_changes_the_place_and_the_other_seat(self):
        for name, n, choice in cases():
            with self.table(name, choice, seed=seed_for(5)) as table:
                for seat in ("ada", "bo"):
                    self.assertNotIn(n["watch"], table.offers(seat))
                table.play(n["place"])
                self.assertEqual((table.zone(n["bag"]), table.zone(n["stand"])), ([], [n["tool"]]))
                self.assertIn(n["watch"], table.offers("bo"))
                table.play(n["watch"], "bo")
                self.assertEqual((table.balance(n["seen"], "bo"), table.balance(n["seen"])), (1, 0))
                # The tool is no longer in the bag, so it cannot be set out twice.
                table.refuse(n["place"])
                table.proof()

    def test_requirement_50_cp05_action_timing_moves_clocks_and_events(self):
        for name, n, choice in cases({"duration": 1}, {"duration": 2}):
            with self.table(name, choice) as table:
                for count in (1, 2):
                    table.play(n["wait"])
                    due = choice["duration"] * count >= 2
                    self.assertEqual(table.state().get("fired") or [], [n["bell"]] if due else [])
                    self.assertEqual(n["after"] in table.offers("bo"), due)
                table.proof()

    def test_requirement_50_cp06_injury_and_cure_change_the_bound_check(self):
        for name, n, choice in cases():
            with self.table(name, choice, seed=seed_for(4, 4, 4)) as table:
                table.play(n["place"])
                table.play(n["hurt"])
                table.play(n["watch"])
                self.assertEqual(table.balance(n["seen"]), 0)
                table.play(n["watch"], "bo")
                self.assertEqual(table.balance(n["seen"], "bo"), 1)
                table.play(n["cure"])
                table.play(n["watch"])
                self.assertEqual((table.balance(n["seen"]), table.rolls()), (1, [4, 4, 4]))
                table.proof()

    def test_requirement_50_cp07_a_grant_reaches_only_authorised_places(self):
        for name, n, choice in cases():
            with self.table(name, choice) as table:
                table.refuse(n["use"])
                table.play(n["learn"])
                table.reload()
                fact = next(row for row in table.engine.campaign.facts if row["id"] == SECRET)
                self.assertEqual(fact["known_by"], ["ada"])
                for seat, knows in (("ada", True), ("bo", False)):
                    self.assertEqual("second arch" in str(table.engine.journal_for(seat)), knows)
                    self.assertEqual(n["use"] in table.offers(seat), knows)
                    self.assertEqual(table.balance(n["clue"], seat), int(knows))
                table.play(n["use"])
                table.refuse(n["use"], "bo")
                table.proof()

    def test_requirement_50_cp08_one_procedure_serves_tools_symbols_and_a_crew(self):
        for name, n, choice in cases({"helper_gain": 1}, {"helper_gain": 2}):
            with self.table(name, choice, seed=seed_for(1, 2, sides=2)) as table:
                gain = choice["helper_gain"]
                table.play(n["place"])
                table.play(n["by_tool"])
                self.assertEqual(table.balance(n["stock"]), gain)
                table.play(n["by_symbol"])
                self.assertEqual(table.balance(n["stock"]), 2 * gain)
                table.play(n["by_symbol"])
                self.assertEqual(table.balance(n["stock"]), 2 * gain)
                table.play(n["by_crew"])
                table.play(n["by_crew"], "bo")
                self.assertEqual((table.balance(n["stock"]), table.balance(n["stock"], "bo")), (2 * gain, gain))
                table.proof()

    def test_requirement_50_cp09_broken_dependencies_never_reach_a_table(self):
        for name, n in PARTS.items():
            for drop, missing in (({"without_action": n["helper"]}, n["helper"]),
                                  ({"without_balance": n["guard"]}, n["guard"]),
                                  ({"without_balance": n["skill"]}, n["skill"])):
                with self.subTest(book=name, missing=missing):
                    found = refused_publication(project(name, **drop))
                    named = (f"missing reference {missing}", "the cost names a resource that does not exist")
                    self.assertTrue(any(row in named for row in found), found)
            # A fact no scene holds has no consumer, so the action is withheld and spends nothing.
            with self.subTest(book=name, missing="fact"), published(project(name)) as table:
                self.assertNotIn(n["learn"], table.offers())
                table.refuse(n["learn"])
                self.assertEqual(table.balance(n["clue"]), 0)


# Each shipped ruleset beside Dicebound: an easy and a hard try on the same dice, and what
# the ruleset itself calls harder. ``None`` has no checks. Its cards cost points instead.
D20 = ({"dc": 12}, {"dc": 19}, [5])
STORYTELLER = ({"dc": 5}, {"dc": 8}, [6] * 30)
LADDER = ({"dc": 2}, {"dc": 6}, [5] * 30)
PERCENT = ({"difficulty": "regular"}, {"difficulty": "extreme"}, [1] * 3)
SHIPPED = {
    "amber": ({"target_rank": 30}, {"target_rank": 1}, []),
    "brp": PERCENT, "coc7": PERCENT,
    "contextbound": ({"dc": 12}, {"dc": 19}, [3] * 4), "fate": ({"dc": 12}, {"dc": 19}, [3] * 4),
    "d20": D20, "ember-lite": D20, "fifth": D20, "fourth": D20, "icrpg": D20,
    "fitd": ({"effect": "great"}, {"effect": "limited"}, [5] * 11),
    "gumshoe": LADDER, "ore": LADDER, "osr": LADDER, "quorum": LADDER, "relay-compact": LADDER,
    "gurps": ({}, {"penalty": 1}, [4, 4, 3]),
    "storyteller": STORYTELLER, "vampire-masquerade": STORYTELLER, "world-of-darkness": STORYTELLER,
    "tiny": ({}, {"penalty": 1}, [1, 6]),
    "year-zero": ({}, {"penalty": 3}, [1] * 9 + [6] * 20),
    "ash-ledger": None, "lantern-struggle": None,
}


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class ShippedRulesets(unittest.TestCase):
    def table(self, ruleset, store):
        scene = {
            "id": ruleset + "-hall", "title": "Hall", "ruleset": ruleset, "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [{"id": "ada", "name": "Ada", "hp": 10, "skills": {"Guns": 11},
                       "abilities": {"Guns": 11}}],
        }
        built = Scenario.from_dict(scene).build_campaign(scene["id"], seed=7)
        store.create_campaign(built)
        return Engine(built, store=store, roller=FakeRoller())

    def test_requirement_50_cp01_every_shipped_ruleset_has_a_harder_try(self):
        """The same dice succeed, or do more, when the try is easy. A reload keeps the answer."""
        playable = set()
        for ruleset in [row["id"] for row in systems.list_profiles()]:
            store = StateStore(enable_mirror=False)
            self.addCleanup(store.close)
            try:
                self.table(ruleset, store)
            except ValueError:
                continue  # A book with no rules of its own cannot start a table.
            playable.add(ruleset)
            if SHIPPED.get(ruleset) is None:
                continue
            easy, hard, faces = SHIPPED[ruleset]
            results = []
            for try_ in (easy, hard):
                with self.subTest(ruleset=ruleset, **try_), core_bridge.python_gameplay_disabled():
                    fresh = StateStore(enable_mirror=False)
                    self.addCleanup(fresh.close)
                    engine = self.table(ruleset, fresh)
                    engine.roller = FakeRoller(faces=list(faces))
                    spec = {"type": "check", "actor": "ada", "ability": "Guns",
                            "command_id": "try", **try_}
                    results.append(execute_action(dict(spec), engine)["result"])
                    again = Engine(fresh.load_campaign(engine.campaign.id), store=fresh)
                    kept = execute_action(dict(spec), again)
                    self.assertTrue(kept["duplicate"])
                    self.assertEqual(kept["result"], results[-1])
            with self.subTest(ruleset=ruleset):
                if ruleset == "fitd":
                    # Position and effect never turn a hit into a miss. They set how much it does.
                    self.assertEqual([row["clock_ticks"] for row in results], [3, 1])
                else:
                    self.assertEqual([row["success"] for row in results], [True, False])
        self.assertEqual(playable, set(SHIPPED) | {"dicebound"})

    def test_requirement_50_cp01_shipped_difficulty_changes_the_wound_and_the_next_action(self):
        """The first die is 11 and Ada adds 4. One more point of armour saves Bo's last hit point."""
        for family, name in (("d20", "ac"), ("fifth", "ac"), ("fourth", "defence"),
                             ("osr", "attack_target")):
            for difficulty in (15, 16):
                authored = {"id": f"{family}-{difficulty}", "name": family, "family": "blank",
                            "procedures_intent": "replace",
                            "procedures": DOCUMENTS[family](**{name: difficulty})}
                party = [{"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": 4, "WIS": 4}},
                         {"id": "bo", "name": "Bo", "hp": 1}]
                with self.subTest(family=family, difficulty=difficulty), published(
                    authored, seed=seed_for(11, sides=20), party=party,
                ) as table:
                    self.assertIn("attack", table.offers())
                    table.play("attack", target="bo")
                    hit = difficulty == 15
                    self.assertEqual((table.balance("mark"), table.balance("hp", "bo")),
                                     (int(hit), int(not hit)))
                    # Nobody is left to attack once Bo is down.
                    self.assertEqual("attack" in table.offers(), not hit)
                    if hit:
                        table.refuse("attack", target="bo")
                    table.proof()


DOCK = Path(__file__).resolve().parent / "python_games" / "scenarios" / "nightmare_dicebound.yaml"


def mark(scene, name="barrel"):
    dock = next(row for row in scene["locations"] if row["id"] == "the-dock")
    return next(row for row in dock["features"] if row["id"] == name)["mark"]


class Dock:
    """The shipped dock on its Rust pin, stored in a file."""

    def __init__(self, folder, scene):
        path = Path(folder) / "dock.yaml"
        path.write_text(yaml.safe_dump(scene, sort_keys=False), encoding="utf-8")
        (Path(folder) / scene["journal_file"]).write_bytes((DOCK.parent / scene["journal_file"]).read_bytes())
        self.path, self.sent = str(Path(folder) / "dock.sqlite"), []
        self.store = StateStore(self.path, enable_mirror=False)
        campaign = load_scenario(str(path)).build_campaign("installed-dock")
        self.store.create_campaign(campaign)
        self.engine = Engine(campaign, store=self.store, roller=FakeRoller())
        assert dicebound_play.pinned(self.engine) is not None

    @property
    def pc(self):
        return self.engine._resolve("pc")

    def play(self, kind, *faces, **extra):
        """One command on known dice, then a reload and the same command again."""
        self.engine.roller = FakeRoller(faces=list(faces))
        spec = {"type": kind, "actor": "pc", "command_id": f"d{len(self.sent)}", **extra}
        self.sent.append(spec)
        result = execute_action(deepcopy(spec), self.engine)
        self.store.close()
        self.store = StateStore(self.path, enable_mirror=False)
        self.engine = Engine(self.store.load_campaign("installed-dock"), store=self.store, roller=FakeRoller())
        held = signature(self.engine.campaign)
        assert execute_action(deepcopy(spec), self.engine).get("duplicate") is True
        assert signature(self.engine.campaign) == held
        return result

    def refuse(self, kind, error=EngineError, **extra):
        held = signature(self.engine.campaign)
        with unittest.TestCase().assertRaises(error):
            execute_action({"type": kind, "actor": "pc", **extra}, self.engine)
        assert signature(self.engine.campaign) == held, "a refusal changed the dock"


@contextmanager
def dock(change=None, *, rules=None):
    """The shipped scenario with one authored choice changed."""
    scene = yaml.safe_load(DOCK.read_text(encoding="utf-8"))
    if change:
        change(scene)
    whole = systems.profile_for

    def tuned(name=None, **kwargs):
        profile = deepcopy(whole(name, **kwargs))
        profile.setdefault("rules", {}).update(rules or {})
        return profile

    with TemporaryDirectory() as folder, patch.object(
        systems, "profile_for", tuned
    ), core_bridge.python_gameplay_disabled():
        table = Dock(folder, scene)
        try:
            yield table
        finally:
            table.store.close()


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class ShippedDicebound(unittest.TestCase):
    def test_requirement_50_cp01_dock_difficulty_changes_the_look_and_the_recall(self):
        for dc, seen in ((9, True), (19, False)):
            with self.subTest(dc=dc), dock(lambda scene, dc=dc: mark(scene)["check"].update(dc=dc)) as table:
                table.engine.glance("pc")
                table.pc.data["pool"] = {"Vision": 1, "Insight": 1}
                points = int(table.pc.data.get("face_points") or 0)
                result = table.play("study", 10, feature="barrel")
                self.assertEqual(bool(result.get("revealed")), seen)
                self.assertEqual(int(table.pc.data.get("face_points") or 0) - points, int(seen))
                if seen:
                    table.play("recall", feature="barrel")
                    self.assertIn("dock-barrel", {row["id"] for row in table.engine.journal_for("pc")})
                else:
                    table.refuse("recall", feature="barrel")

    def test_requirement_50_cp02_dock_an_edited_face_changes_proficiency_and_spending(self):
        for edited in (True, False):
            with self.subTest(edited=edited), dock() as table:
                glass = next(die for die in table.pc.data["dice"] if die["id"] == "glass")
                blank = next(i for i, face in enumerate(glass["faces"]) if not normalise_face(face))
                before = proficiency_from_dice(table.pc.data["dice"]).get("Vision", 0)
                if edited:
                    table.pc.data["face_points"] = 1
                    table.play("spend_face", die="glass", face=blank, attribute="Vision")
                after = proficiency_from_dice(table.pc.data["dice"]).get("Vision", 0)
                self.assertEqual(after - before, int(edited))
                # Only the edited face shows. Every other die lands on a blank or another symbol.
                table.engine.glance("pc")
                others = {die["id"]: next(i for i, face in enumerate(die["faces"]) if "Vision" not in normalise_face(face))
                          for die in table.pc.data["dice"]}
                faces = [blank + 1 if die["id"] == "glass" else others[die["id"]] + 1 for die in table.pc.data["dice"]]
                table.play("roll_round", *faces, tick_clock=False)
                self.assertEqual(table.pc.data["pool"].get("Vision", 0), int(edited))
                if edited:
                    table.play("study", 20, feature="barrel")
                else:
                    table.refuse("study", UnaffordableError, feature="barrel")

    def test_requirement_50_cp03_dock_reaction_allowance_changes_the_responses(self):
        for allowance in (1, 2):
            with self.subTest(allowance=allowance), dock(rules={"reactions_per_round": allowance}) as table:
                townsman_here(table.engine)
                table.engine._ensure_fight(table.pc)
                table.play("roll_round", 1, 1, 1, 1, 17, 2, tick_clock=False)
                offered = [row["id"] for row in table.pc.data["pending_attack"]["reactions"]]
                self.assertGreaterEqual(len(offered), 2)
                table.pc.data["pool"] = {"Brawn": 2, "Finesse": 2, "Vision": 2, "Insight": 2}
                table.play("react", 20, 1, 1, 1, reaction=offered[0])
                if allowance == 1:
                    table.refuse("react", ReactionError, reaction=offered[1])
                else:
                    table.play("react", 20, 1, 1, 1, reaction=offered[1])
                self.assertEqual(int(table.pc.data["reactions_used"]), allowance)

    def test_requirement_50_cp04_dock_a_lantern_in_hand_holds_back_the_fog(self):
        for lit in (True, False):
            with self.subTest(lit=lit), dock() as table:
                give(table.engine, "lantern")
                warp(table.engine, "the-causeway")
                if lit:
                    table.play("equip", item="lantern")
                sanity = table.pc.data["sanity"]
                table.play("roll_round", 1, 1, 1, 1)
                self.assertEqual(table.pc.data["sanity"] < sanity, not lit)

    def test_requirement_50_cp05_dock_rounds_move_the_captain_and_a_delay_holds_him(self):
        for waited in (False, True):
            with self.subTest(waited=waited), dock() as table:
                give(table.engine, "lantern")
                table.play("equip", item="lantern")
                if waited:
                    table.pc.data["pool"] = {"Insight": 1}
                    table.engine.roller = FakeRoller(faces=[20])
                    table.engine.talk("pc", "wait")
                for _ in range(3):
                    self.assertEqual(table.engine.captain_state("pc"), "here")
                    table.play("roll_round", 1, 1, 1, 1)
                self.assertEqual(table.engine.captain_state("pc"), "here" if waited else "left")

    def test_requirement_50_cp06_dock_an_injury_stops_a_hand_and_a_cure_returns_it(self):
        with dock() as table:
            give(table.engine, "knife")
            table.play("equip", item="knife")
            townsman_here(table.engine)
            table.engine.roller = FakeRoller(faces=[2])
            table.engine.apply_damage("pc", 1, source="test")
            card = table.pc.data["ailments"][0]
            swing = {"item": "knife", "ability": "quick_slash", "target": "red townsman"}
            table.pc.data["pool"] = {"Finesse": 1, "Brawn": 2}
            table.refuse("use_ability", **swing)
            table.engine.cure_ailment("pc", card["id"])
            self.assertEqual((table.pc.data.get("ailments") or [], table.pc.data["pool"]), ([], {"Finesse": 1}))
            self.assertTrue(table.play("use_ability", 2, **swing)["ok"])
            self.assertEqual(table.engine._resolve("enemy-Red Townsman").hp, 4)

    def test_requirement_50_cp07_dock_a_recall_reaches_only_the_seat_that_paid(self):
        def second_seat(scene):
            scene["party"].append({**deepcopy(scene["party"][0]), "id": "bo", "name": "Bo"})

        with dock(second_seat) as table:
            table.engine.glance("pc")
            table.pc.data["pool"] = {"Vision": 1, "Insight": 1}
            table.play("study", 20, feature="barrel")
            table.play("recall", feature="barrel")
            for seat, knows in (("pc", True), ("bo", False)):
                self.assertEqual("dock-barrel" in {row["id"] for row in table.engine.journal_for(seat)}, knows)
            knowers = {who for fact in table.engine.campaign.facts if fact.id == "dock-barrel"
                       for who in fact.known_by}
            self.assertNotIn("bo", knowers)

    def test_requirement_50_cp08_dock_one_pool_pays_for_tools_symbols_and_fists(self):
        with dock() as table:
            give(table.engine, "knife")
            townsman_here(table.engine)
            table.pc.data["pool"] = {"Brawn": 1, "Finesse": 1, "Vision": 1}
            # A knife in the pack is not a weapon yet.
            table.engine._ensure_fight(table.pc)
            table.refuse("use_ability", item="knife", ability="quick_slash", target="red townsman")
            table.pc.data["scenes"]["the-dock"].pop("threat", None)
            table.play("equip", item="knife")
            table.play("use_ability", 2, item="knife", ability="quick_slash", target="red townsman")
            self.assertEqual(table.pc.data["pool"], {"Brawn": 1, "Vision": 1})
            table.play("strike", 15, target="red townsman", attribute="Brawn")
            self.assertEqual(table.pc.data["pool"], {"Vision": 1})
            values = table.engine.campaign.procedure_state["values"]
            self.assertEqual([values[f'["pc", "{name}"]'] for name in ("Brawn", "Finesse", "Vision")], [0, 0, 1])

    def test_requirement_50_one_evening_on_the_dock_from_a_new_face_to_an_answered_blow(self):
        """One seat plays the whole loop on what its own dice show. ``play`` reloads and retries each step."""
        def second_seat(scene):
            scene["party"].append({**deepcopy(scene["party"][0]), "id": "bo", "name": "Bo"})

        def face(die, *wanted):
            shown = [normalise_face(face) for face in die["faces"]]
            return next((i + 1 for want in wanted for i, face in enumerate(shown) if want in face), 1)

        with dock(second_seat) as table:
            other = deepcopy(table.engine._resolve("bo").data["dice"])
            # The knife and lantern are found, but nothing is in hand yet.
            for item in ("knife", "lantern"):
                give(table.engine, item)
            table.engine.glance("pc")
            glass = next(die for die in table.pc.data["dice"] if die["id"] == "glass")
            blank = next(i for i, face in enumerate(glass["faces"]) if not normalise_face(face))
            table.pc.data["face_points"] = 1
            table.play("spend_face", die="glass", face=blank, attribute="Insight")

            def throw(*wanted, after=()):
                dice = table.pc.data["dice"]
                return table.play("roll_round", *(face(die, *wanted) for die in dice), *after, tick_clock=False)

            # The new face and the old ones pay for a look at the seal, then for the memory of it.
            throw("Vision", "Insight")
            self.assertGreaterEqual(table.pc.data["pool"].get("Vision", 0), 1)
            self.assertTrue(table.play("study", 20, feature="barrel")["revealed"])
            throw("Insight")
            self.assertGreaterEqual(table.pc.data["pool"].get("Insight", 0), 1)
            table.play("recall", feature="barrel")
            for seat, knows in (("pc", True), ("bo", False)):
                self.assertEqual("dock-barrel" in {row["id"] for row in table.engine.journal_for(seat)}, knows)
            # Knowing the mark does not open the barrel.
            self.assertNotIn("barrel", table.engine.scene("pc").get("examined") or [])

            table.play("equip", item="knife")
            townsman_here(table.engine)
            table.engine._ensure_fight(table.pc)
            throw("Brawn", "Finesse", after=(10, 2))
            table.play("react", 20, 1, 1, 1, reaction=table.pc.data["pending_attack"]["reactions"][0]["id"])
            if table.pc.data.get("pending_attack"):
                table.play("resolve", 1, 1)
            before = table.engine._resolve("enemy-Red Townsman").hp
            throw("Finesse", after=(2, 1))
            if table.pc.data.get("pending_attack"):
                table.play("resolve", 1, 1)
            self.assertTrue(table.play(
                "use_ability", 2, item="knife", ability="quick_slash", target="red townsman")["ok"])
            self.assertLess(table.engine._resolve("enemy-Red Townsman").hp, before)
            self.assertEqual(table.engine._resolve("bo").data["dice"], other)

    def test_requirement_50_cp09_dock_a_pin_without_its_procedure_refuses(self):
        with dock() as table:
            townsman_here(table.engine)
            table.pc.data["pool"] = {"Brawn": 1}
            held = table.engine.campaign.runtime["dicebound"]["document"]
            held["procedures"] = [row for row in held["procedures"] if row["id"] != "strike_brawn"]
            table.refuse("strike", target="red townsman", attribute="Brawn")


def give(engine, item):
    """Put a dock tool in the pack, as if it had been found and stowed."""
    if item == "knife":
        engine.add_item("pc", "knife")
        blade = engine._world_item("knife")
        blade.data["at"], blade.data["held_by"] = None, "pc"
        return
    engine._scene(engine._resolve("pc"), create=True)["revealed"] = [item]
    engine.take("pc", item)
    engine.unequip("pc", item)


if __name__ == "__main__":
    unittest.main()
