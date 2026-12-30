"""Multi-attack enemies with an authored selection die (decision D-032).

The Red Townsman has two attacks: a D6 picks which one a blow uses (1-5 Strike,
6 Heavy Blow). The mechanism is general: ``attacks`` + ``attack_choice`` on any
enemy; enemies without them behave exactly as before.
"""
import copy
import os
import unittest

import yaml

from dmcore import attacks as atk
from dmcore import kit as kits
from dmcore import theater
from dmcore.dice import Roller
from dmcore.scenario import Scenario

from ._util import FakeRoller, BaseTest
from .test_dicebound import dock, townsman_here

HERE = os.path.dirname(__file__)
DOCK_YAML = os.path.join(HERE, "python_games", "scenarios", "nightmare_dicebound.yaml")

STRIKE = {"id": "strike", "name": "Strike", "damage": "1d4"}
HEAVY = {"id": "heavy-blow", "name": "Heavy Blow", "damage": "1d6+1"}


def good_enemy():
    return {
        "name": "Test Foe", "hp": 3, "ac": 8,
        "attacks": [dict(STRIKE), dict(HEAVY)],
        "attack_choice": {"die": "d6", "table": [
            {"range": [1, 5], "attack": "strike"},
            {"range": [6, 6], "attack": "heavy-blow"},
        ]},
    }


class TestSelectionSchema(unittest.TestCase):
    def test_the_authored_shape_is_valid(self):
        self.assertEqual(atk.validate(good_enemy()), [])

    def test_a_plain_enemy_has_nothing_to_validate(self):
        self.assertEqual(atk.validate({"name": "Rat", "hp": 1, "damage": "1d3"}), [])

    def test_accepts_single_face_scalar_and_text_ranges(self):
        foe = good_enemy()
        foe["attack_choice"]["table"] = [
            {"range": "1-5", "attack": "strike"}, {"range": 6, "attack": "heavy-blow"}]
        self.assertEqual(atk.validate(foe), [])
        self.assertEqual(atk.pick(foe, 6)[0]["id"], "heavy-blow")

    def _errors(self, mutate):
        foe = good_enemy()
        mutate(foe)
        return "\n".join(atk.validate(foe))

    def test_unsupported_die_is_rejected(self):
        for die in ("d7", "d3", "banana", 0, None):
            text = self._errors(lambda f, die=die: f["attack_choice"].update(die=die))
            self.assertIn("not supported", text, die)

    def test_every_supported_die_is_accepted(self):
        for sides in atk.SUPPORTED_SIDES:
            foe = good_enemy()
            foe["attack_choice"] = {"die": f"d{sides}", "table": [
                {"range": [1, sides - 1], "attack": "strike"},
                {"range": [sides, sides], "attack": "heavy-blow"}]}
            self.assertEqual(atk.validate(foe), [], sides)

    def test_missing_faces_are_named(self):
        text = self._errors(lambda f: f["attack_choice"]["table"].pop())
        self.assertIn("leaves face 6 uncovered on the d6", text)
        text = self._errors(lambda f: f["attack_choice"]["table"][0].update(range=[2, 3]))
        self.assertIn("faces 1, 4-5 uncovered", text)

    def test_overlapping_faces_are_named(self):
        text = self._errors(lambda f: f["attack_choice"]["table"][1].update(range=[5, 6]))
        self.assertIn("face 5 is covered by rows 1 and 2", text)

    def test_unknown_attack_id_is_rejected(self):
        text = self._errors(lambda f: f["attack_choice"]["table"][1].update(attack="slam"))
        self.assertIn("unknown attack 'slam'", text)

    def test_out_of_range_and_backwards_ranges_are_rejected(self):
        text = self._errors(lambda f: f["attack_choice"]["table"][1].update(range=[6, 7]))
        self.assertIn("falls outside 1-6", text)
        text = self._errors(lambda f: f["attack_choice"]["table"][0].update(range=[5, 1]))
        self.assertIn("runs backwards", text)
        text = self._errors(lambda f: f["attack_choice"]["table"][0].update(range="soon"))
        self.assertIn("must be [from, to]", text)

    def test_attack_definitions_are_checked(self):
        text = self._errors(lambda f: f["attacks"][1].update(id="strike"))
        self.assertIn("defined twice", text)
        text = self._errors(lambda f: f["attacks"][0].pop("damage"))
        self.assertIn("has no damage formula", text)
        text = self._errors(lambda f: f["attacks"][0].update(damage="lots"))
        self.assertIn("damage", text)
        text = self._errors(lambda f: f["attacks"][0].update(id=""))
        self.assertIn("has no id", text)

    def test_choice_without_attacks_and_several_attacks_without_choice(self):
        text = self._errors(lambda f: f.pop("attacks"))
        self.assertIn("needs attacks to choose from", text)
        text = self._errors(lambda f: f.pop("attack_choice"))
        self.assertIn("need an attack_choice", text)

    def test_one_selection_rule_per_enemy(self):
        text = self._errors(lambda f: f.update(attack_table=[{"band": "2-40", "damage": "1d4"}]))
        self.assertIn("two selection rules", text)

    def test_a_single_attack_needs_no_rule(self):
        foe = {"name": "Rat", "attacks": [dict(STRIKE)]}
        self.assertEqual(atk.validate(foe), [])

    def test_scenario_validation_rejects_a_bad_authored_enemy(self):
        with open(DOCK_YAML) as fh:
            data = yaml.safe_load(fh)
        townsman = data["encounters"][0]["enemies"][0]
        self.assertEqual(townsman["name"], "Red Townsman")
        self.assertEqual(
            [i for i in Scenario.from_dict(copy.deepcopy(data)).validate()
             if "Townsman" in i], [])
        townsman["attack_choice"]["table"][1]["range"] = [5, 6]
        townsman["attack_choice"]["table"][0]["attack"] = "ghost"
        issues = [i for i in Scenario.from_dict(data).validate() if "Red Townsman" in i]
        joined = "\n".join(issues)
        self.assertIn("covered by rows 1 and 2", joined)
        self.assertIn("unknown attack 'ghost'", joined)
        self.assertIn("The Red Procession", joined)

    def test_kit_keeps_and_cleans_the_authored_shape(self):
        raw = good_enemy()
        raw["id"] = "test-foe"
        raw["attack_choice"]["die"] = "D6"
        raw["attack_choice"]["table"][0]["range"] = "1-5"
        entry = kits.normalize_kit({"enemies": {"test-foe": raw}})["enemies"]["test-foe"]
        self.assertEqual(entry["attack_choice"]["die"], "d6")
        self.assertEqual(entry["attack_choice"]["table"][0]["range"], [1, 5])
        self.assertEqual([a["id"] for a in entry["attacks"]], ["strike", "heavy-blow"])
        self.assertEqual(atk.validate(entry), [])

    def test_kit_never_repairs_a_broken_rule_into_a_valid_one(self):
        raw = good_enemy()
        raw["id"] = "test-foe"
        raw["attack_choice"]["table"][1]["range"] = "nope"
        entry = kits.normalize_kit({"enemies": {"test-foe": raw}})["enemies"]["test-foe"]
        self.assertTrue(atk.validate(entry))


class TestTownsmanAuthoring(BaseTest):
    def test_the_townsman_is_authored_with_a_d6_over_two_attacks(self):
        _, eng, _ = dock()
        foe = eng._resolve("enemy-Red Townsman")
        self.assertEqual([a["id"] for a in foe.data["attacks"]], ["strike", "heavy-blow"])
        self.assertEqual(foe.data["attacks"][0]["damage"], "1d4")      # the old single attack
        self.assertEqual(foe.data["attack_choice"]["die"], "d6")
        self.assertEqual(atk.validate(foe.data), [])

    def test_the_catalog_kit_and_the_scenario_agree(self):
        from dmcore.systems import profile_for
        template = profile_for("dicebound")["kit"]["enemies"]["red-townsman"]
        _, eng, _ = dock()
        foe = eng._resolve("enemy-Red Townsman")
        self.assertEqual(template["attacks"], foe.data["attacks"])
        self.assertEqual(template["attack_choice"], foe.data["attack_choice"])


class TestStudioWrite(unittest.TestCase):
    """What Studio's Board writes through ``studio_author`` is what the engine reads."""

    def _board(self, tmp_path):
        import json
        from pathlib import Path
        from dmcore.author import read_document
        from ._util import copy_scenario
        path = Path(copy_scenario(DOCK_YAML, tmp_path, "dock.yaml"))
        path.write_text(path.read_text().replace("built_in: true\n", "", 1))
        current = read_document(str(path))
        enc = next(e for e in current["encounters"] if e["id"] == "red-procession")
        threat = {"id": enc["id"], "name": enc["name"], "trigger": enc.get("trigger", ""),
                  "note": enc.get("note", ""), "place": enc["location"],
                  "enemies": json.dumps(enc["enemies"]), "reward": json.dumps(enc.get("reward", []))}
        before = {"title": current["title"], "starting": current["starting_location"],
                  "ruleset": current["ruleset"], "description": "", "setup": "", "voice": "",
                  "art": "", "places": [], "items": [], "facts": [], "sheets": [],
                  "aims": [], "people": [], "threats": [threat]}
        return path, before, threat, enc

    def test_a_studio_edit_of_the_attacks_is_saved_and_read_back_by_the_engine(self):
        import json, tempfile
        from pathlib import Path
        from dmcore.author import read_document
        from dmcore.studio_author import apply_board
        with tempfile.TemporaryDirectory() as tmp:
            path, before, threat, enc = self._board(Path(tmp))
            enemies = copy.deepcopy(enc["enemies"])
            enemies[0]["attacks"][1]["damage"] = "1d8"
            after = {**before, "threats": [{**threat, "enemies": json.dumps(enemies)}]}
            request = {"source": path.read_text(), "before": before, "after": after, "dry": False}
            saved = apply_board(path, request)
            self.assertTrue(saved["ok"], saved)
            written = read_document(str(path))
            row = next(e for e in written["encounters"] if e["id"] == "red-procession")
            self.assertEqual(row["enemies"][0]["attacks"][1]["damage"], "1d8")
            self.assertEqual(row["enemies"][0]["attack_choice"]["die"], "d6")
            sc = Scenario.from_dict(written)
            self.assertEqual([i for i in sc.validate() if "attack" in i], [])

    def test_a_studio_save_with_a_broken_selection_rule_is_refused(self):
        import json, tempfile
        from pathlib import Path
        from dmcore.studio_author import apply_board
        with tempfile.TemporaryDirectory() as tmp:
            path, before, threat, enc = self._board(Path(tmp))
            enemies = copy.deepcopy(enc["enemies"])
            enemies[0]["attack_choice"]["table"][1]["range"] = [5, 6]   # face 5 twice
            after = {**before, "threats": [{**threat, "enemies": json.dumps(enemies)}]}
            source = path.read_text()
            result = apply_board(path, {"source": source, "before": before, "after": after, "dry": False})
            self.assertFalse(result["ok"])
            self.assertIn("covered by rows 1 and 2", json.dumps(result))
            self.assertEqual(path.read_text(), source)


class TestSelectionDie(BaseTest):
    def _open(self, eng, d20=10, face=1):
        loc = eng.campaign.entities.get(eng.campaign.current_location)
        if loc is not None:
            loc.data["environment"] = "lit"
        townsman_here(eng)
        pc = eng._resolve("pc")
        eng._ensure_fight(pc)
        eng.roller = FakeRoller(faces=[d20, face])
        return eng.begin_pending_attack(pc, "red townsman")

    def test_faces_one_to_five_are_the_weak_attack_and_six_the_strong(self):
        for face, want_id, want_damage in [
                (1, "strike", "1d4"), (2, "strike", "1d4"), (3, "strike", "1d4"),
                (4, "strike", "1d4"), (5, "strike", "1d4"), (6, "heavy-blow", "1d6+1")]:
            _, eng, _ = dock()
            pending = self._open(eng, face=face)
            self.assertEqual(pending["attack_id"], want_id, face)
            self.assertEqual(pending["damage"], want_damage, face)
            pick = pending["attack_choice"]
            self.assertEqual((pick["die"], pick["sides"], pick["face"]), ("d6", 6, face))
            self.assertEqual(pick["attack_id"], want_id)
            self.assertEqual(pick["attack_name"], "Heavy Blow" if face == 6 else "Strike")
            self.assertEqual(pending["attack_name"], pick["attack_name"])

    def test_the_selection_die_is_a_logged_engine_roll_after_the_d20(self):
        _, eng, _ = dock()
        self._open(eng, d20=14, face=6)
        rolls = eng.campaign.roll_log[-2:]
        self.assertEqual([r.formula for r in rolls], ["1d20", "1d6"])
        self.assertEqual(rolls[1].dice, [6])
        self.assertEqual(rolls[1].actor, "enemy-Red Townsman")
        self.assertIn("chooses an attack", rolls[1].purpose)
        self.assertEqual(rolls[1].outcome, "Heavy Blow")
        self.assertEqual(eng._resolve("pc").data["pending_attack"]["d20"], 14)

    def test_the_resolved_round_outcome_carries_the_die_and_the_attack(self):
        _, eng, _ = dock()
        self._open(eng, d20=15, face=6)
        eng.roller = FakeRoller(faces=[5])      # the 1d6+1 damage die
        res = eng.resolve_pending("pc")
        self.assertTrue(res["hit"])
        self.assertEqual(res["damage"], 6)      # 5 + 1
        self.assertEqual(res["attack_id"], "heavy-blow")
        self.assertEqual(res["attack_choice"]["die"], "d6")
        self.assertEqual(res["attack_choice"]["face"], 6)
        event = [e for e in eng.campaign.event_log if e.type == "enemy_attack"][-1]
        self.assertEqual(event.payload["attack_choice"]["attack_name"], "Heavy Blow")
        last = next(r for r in reversed(eng._results) if r.get("kind") == "enemy_attack")
        self.assertEqual(last["attack_choice"]["face"], 6)

    def test_the_weak_blow_rolls_its_own_damage_die(self):
        _, eng, _ = dock()
        self._open(eng, d20=15, face=2)
        eng.roller = FakeRoller(faces=[3])
        res = eng.resolve_pending("pc")
        self.assertEqual(res["damage"], 3)
        self.assertEqual(res["attack_name"], "Strike")

    def test_theater_payloads_show_the_die(self):
        _, eng, _ = dock()
        pending = self._open(eng, face=6)
        shown = theater.from_incoming(pending)
        self.assertEqual(shown["attack_choice"]["face"], 6)
        self.assertEqual(shown["attack_id"], "heavy-blow")
        self.assertIn("d6 6 → Heavy Blow", shown["note"])
        eng.roller = FakeRoller(faces=[2])
        done = theater.from_enemy_attack(eng.resolve_pending("pc"))
        self.assertEqual(done["attack_choice"]["die"], "d6")
        self.assertEqual(done["attack_name"], "Heavy Blow")

    def test_round_opening_rolls_pool_then_d20_then_the_attack_die(self):
        _, eng, _ = dock()
        loc = eng.campaign.entities.get(eng.campaign.current_location)
        loc.data["environment"] = "lit"
        townsman_here(eng)
        eng._ensure_fight(eng._resolve("pc"))
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 10, 6])
        eng.roll_round("pc")
        pending = eng._resolve("pc").data["pending_attack"]
        self.assertEqual(pending["d20"], 10)
        self.assertEqual(pending["attack_choice"]["face"], 6)
        self.assertEqual(pending["attack_name"], "Heavy Blow")

    def test_seeded_selection_is_reproducible_and_follows_the_table(self):
        def run(seed):
            seen = []
            for _ in range(12):
                _, eng, _ = dock()
                eng.roller = Roller(seed=seed + len(seen))
                loc = eng.campaign.entities.get(eng.campaign.current_location)
                loc.data["environment"] = "lit"
                townsman_here(eng)
                pc = eng._resolve("pc")
                eng._ensure_fight(pc)
                pending = eng.begin_pending_attack(pc, "red townsman")
                pick = pending["attack_choice"]
                self.assertEqual(pick["attack_id"], "heavy-blow" if pick["face"] == 6 else "strike")
                seen.append((pick["face"], pick["attack_id"]))
            return seen
        first = run(40)
        self.assertEqual(first, run(40))
        faces = {face for face, _ in first + run(500)}
        self.assertTrue(faces <= set(range(1, 7)))

    def test_a_full_seeded_fight_with_the_townsman_end_to_end(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        loc = eng.campaign.entities.get(eng.campaign.current_location)
        loc.data["environment"] = "lit"
        townsman_here(eng)
        eng._ensure_fight(pc)
        pc.data["hp"] = pc.data["max_hp"] = 200
        picked = set()
        eng.roller = Roller(seed=2026)
        for _ in range(20):
            if pc.data.get("pending_attack"):
                eng.resolve_pending("pc")
            pending = eng.begin_pending_attack(pc, "red townsman")
            self.assertIsNotNone(pending)
            pick = pending["attack_choice"]
            picked.add(pick["attack_id"])
            expect = "heavy-blow" if pick["face"] == 6 else "strike"
            self.assertEqual(pending["attack_id"], expect)
            res = eng.resolve_pending("pc")
            ceiling = (7 if expect == "heavy-blow" else 4) * (2 if res["d20"] == 20 else 1)
            self.assertLessEqual(res["damage"], ceiling)
            self.assertEqual(res["attack_choice"]["face"], pick["face"])
        self.assertEqual(picked, {"strike", "heavy-blow"})
        d6s = [r for r in eng.campaign.roll_log if r.formula == "1d6"
               and "chooses an attack" in r.purpose]
        self.assertEqual(len(d6s), 20)
        self.assertGreater(sum(1 for r in d6s if r.dice[0] != 6),
                           sum(1 for r in d6s if r.dice[0] == 6))


class TestBackwardCompatible(BaseTest):
    def test_an_enemy_without_attacks_rolls_no_selection_die(self):
        _, eng, _ = dock()
        loc = eng.campaign.entities.get(eng.campaign.current_location)
        loc.data["environment"] = "lit"
        foe = townsman_here(eng)
        for key in ("attacks", "attack_choice"):
            foe.data.pop(key, None)
        pc = eng._resolve("pc")
        eng._ensure_fight(pc)
        eng.roller = FakeRoller(faces=[10])
        before = len(eng.campaign.roll_log)
        pending = eng.begin_pending_attack(pc, "red townsman")
        self.assertEqual(len(eng.campaign.roll_log) - before, 1)      # just the d20
        self.assertIsNone(pending["attack_choice"])
        self.assertIsNone(pending["attack_id"])
        self.assertIsNone(pending["attack_name"])
        self.assertEqual(pending["damage"], "1d4")

    def test_the_boss_table_still_reads_two_d20(self):
        _, eng, _ = dock()
        boss = eng._resolve("enemy-The Bell-Horror")
        self.assertFalse(boss.data.get("attacks"))
        boss.data["location"] = "the-dock"
        eng._ensure_fight(eng._resolve("pc"))
        eng.roller = FakeRoller(faces=[1, 1, 1, 1, 10, 20])
        eng.roll_round("pc")
        pending = eng._resolve("pc").data["pending_attack"]
        self.assertEqual(pending["attack_name"], "Seal-Scream")
        self.assertIsNone(pending["attack_choice"])

    def test_one_authored_attack_is_used_without_a_roll(self):
        _, eng, _ = dock()
        loc = eng.campaign.entities.get(eng.campaign.current_location)
        loc.data["environment"] = "lit"
        foe = townsman_here(eng)
        foe.data["attacks"] = [{"id": "club", "name": "Club", "damage": "1d8"}]
        foe.data.pop("attack_choice", None)
        pc = eng._resolve("pc")
        eng._ensure_fight(pc)
        eng.roller = FakeRoller(faces=[10])
        before = len(eng.campaign.roll_log)
        pending = eng.begin_pending_attack(pc, "red townsman")
        self.assertEqual(len(eng.campaign.roll_log) - before, 1)
        self.assertEqual(pending["attack_name"], "Club")
        self.assertEqual(pending["damage"], "1d8")
        self.assertIsNone(pending["attack_choice"])

    def test_authored_sanity_on_an_attack_is_carried(self):
        _, eng, _ = dock()
        loc = eng.campaign.entities.get(eng.campaign.current_location)
        loc.data["environment"] = "lit"
        foe = townsman_here(eng)
        foe.data["attacks"][1]["sanity"] = -1
        pc = eng._resolve("pc")
        eng._ensure_fight(pc)
        eng.roller = FakeRoller(faces=[10, 6])
        pending = eng.begin_pending_attack(pc, "red townsman")
        self.assertEqual(pending["attack_extra"], {"sanity": -1})


if __name__ == "__main__":
    unittest.main()
