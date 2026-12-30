"""Character creation: each ruleset's builder rules, the premade cast, and the
"who are you" choice at the start of a run.

The rules live in ``dmcore/creation``; the server and both players only draw
what those rules say. These tests pin that every premade is legal under its own
ruleset, that a choice replaces the sheet without touching the run, and that a
built character has to pass the rules before it reaches the table.
"""
from __future__ import annotations

import http.cookiejar
import json
import os
import threading
import unittest
import urllib.error
import urllib.request

from dmcore import creation
from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app, make_server

from ._util import hold_presence_stream
from dmcore.systems import PROFILES, list_profiles

HERE = os.path.dirname(__file__)
SCENARIOS = os.path.join(HERE, "python_games", "scenarios")
TOKEN = "test-token"


def _rulesets() -> list[str]:
    return [row["id"] for row in list_profiles()]


class TestCreationRules(unittest.TestCase):
    def test_shipped_casts_have_three_premades_and_all_offered_sheets_are_legal(self) -> None:
        # Keep the shipped overlay list explicit. Losing its catalogue must fail
        # even when the underlying profile is blank. Author drafts may start empty.
        shipped = set(PROFILES) | {
            "deathtodice", "lantern-struggle", "relay-compact",
            "vampire-masquerade", "world-of-darkness", "year-zero",
        }
        self.assertFalse(shipped.difference(_rulesets()))
        for ruleset in _rulesets():
            with self.subTest(ruleset=ruleset):
                shape = creation.schema(ruleset)
                self.assertTrue(shape["sections"], ruleset)
                cast = creation.premades(ruleset)
                if ruleset in shipped:
                    self.assertGreaterEqual(len(cast), 3, ruleset)
                for row in cast:
                    self.assertEqual(row["issues"], [], f"{ruleset}/{row['id']}")
                    self.assertTrue(row["sheet"]["name"])

    def test_a_rulesets_own_characters_join_the_premades(self) -> None:
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from unittest.mock import patch

        from dmcore import systems

        shipped = creation.catalog_drafts("fate")
        own = {**shipped[0], "id": "own-one", "name": "Rook Calloway"}
        with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
            broken = {**own, "skills": {}}
            with self.assertRaisesRegex(ValueError, "Rook Calloway"):
                systems.save_profile({"id": "fate", "characters": [broken]})
            systems.save_profile({"id": "fate", "characters": [own]})
            offered = creation.premades("fate", systems.profile_for("fate"))
        self.assertEqual(len(offered), len(shipped) + 1)
        self.assertEqual(offered[-1]["id"], "own-one")
        self.assertEqual(offered[-1]["name"], "Rook Calloway")
        self.assertEqual(offered[-1]["issues"], [])

    def test_an_empty_draft_says_what_is_missing(self) -> None:
        for ruleset in _rulesets():
            with self.subTest(ruleset=ruleset):
                checked = creation.check(ruleset, {})
                if creation.template_id(ruleset) == "written":
                    continue
                self.assertFalse(checked["ok"], ruleset)
                self.assertTrue(checked["issues"])

    def test_coc_derives_from_characteristics(self) -> None:
        cast = {row["id"]: row for row in creation.premades("coc7")}
        sheet = next(iter(cast.values()))["sheet"]
        ch = sheet["characteristics"]
        self.assertEqual(sheet["max_hp"], (ch["CON"] + ch["SIZ"]) // 10)
        self.assertEqual(sheet["sanity"], ch["POW"])
        self.assertEqual(sheet["magic_points"], ch["POW"] // 5)

    def test_coc_overspent_occupation_points_are_refused(self) -> None:
        draft = dict(creation.catalog_drafts("coc7")[0])
        skills = dict(draft.get("skills") or {})
        first = (draft.get("occupation_skills") or [next(iter(skills))])[0]
        skills[first] = 99
        draft["skills"] = skills
        checked = creation.check("coc7", draft)
        self.assertFalse(checked["ok"])

    def test_rolling_characteristics_fills_them_in(self) -> None:
        checked = creation.check("coc7", {"method": "roll"}, roll="characteristics", seed=7)
        ch = checked["sheet"]["characteristics"]
        self.assertEqual(set(ch) >= {"STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"}, True)
        self.assertTrue(all(15 <= ch[k] <= 90 for k in ch))

    def test_storyteller_splat_follows_the_ruleset(self) -> None:
        vampire = creation.schema("vampire-masquerade")
        mortal = creation.schema("world-of-darkness")
        keys = lambda shape: {s.get("key") for s in shape["sections"]}
        self.assertIn("disciplines", keys(vampire))
        self.assertNotIn("disciplines", keys(mortal))
        mortal_backgrounds = next(
            s["items"] for s in mortal["sections"] if s.get("key") == "backgrounds")
        self.assertNotIn("Generation", [item["name"] for item in mortal_backgrounds])

    def test_storyteller_creation_follows_engine_lists(self) -> None:
        from dmcore.systems import profile_for
        profile = profile_for("world-of-darkness")
        rules = dict(profile["rules"])
        rules["abilities"] = list(rules.get("abilities") or []) + ["Parkour"]
        procedures = dict(profile["procedures"])
        sheet = dict(procedures.get("sheet") or {})
        sheet["abilities"] = list(sheet.get("abilities") or rules["abilities"])
        if "Parkour" not in sheet["abilities"]:
            sheet["abilities"] = list(sheet["abilities"]) + ["Parkour"]
        procedures["sheet"] = sheet
        profile = {**profile, "rules": rules, "procedures": procedures}
        shape = creation.schema("world-of-darkness", profile)
        skills = next(s for s in shape["sections"] if s.get("key") == "skills")
        names = [item["name"] for item in skills["items"]]
        self.assertIn("Parkour", names)
        self.assertIn("Athletics", names)
        self.assertIn("Parkour", skills["groups"]["Other"])
        enemy_fields = next(
            row["fields"] for row in profile["kit"]["kinds"] if row["id"] == "enemies")
        self.assertIn("pool", enemy_fields)
        self.assertNotIn("ac", enemy_fields)
        rejected = creation.check(
            "world-of-darkness",
            {"name": "Ada", "skills": {"NotAThing": 1}},
            profile=profile,
        )
        self.assertTrue(any("not an Ability" in issue for issue in rejected["issues"]))
        accepted = creation.check(
            "world-of-darkness",
            {"name": "Ada", "skills": {"Parkour": 1}},
            profile=profile,
        )
        self.assertFalse(any("Parkour is not an Ability" in issue for issue in accepted["issues"]))


class TestCharacterChoice(unittest.TestCase):
    scenario = "the_haunting.yaml"

    def setUp(self) -> None:
        self.app = build_app(
            os.path.join(SCENARIOS, self.scenario), db=":memory:", campaign_id="chargen",
            provider=ScriptedProvider(["The house is quiet."]), seed=1, token=TOKEN,
        )
        self.httpd = make_server(self.app, "127.0.0.1", 0)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()
        self.opener = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
        self.opener.open(f"http://127.0.0.1:{self.port}/?k={TOKEN}").read()
        party = self.app._party_pcs()
        if len(party) > 1:
            code, _ = self._post("/api/seats/claim", {"seat": party[0].id})
            self.assertEqual(code, 200)
        self._presence = hold_presence_stream(
            self.opener, f"http://127.0.0.1:{self.port}/api/stream")

    def tearDown(self) -> None:
        stream = getattr(self, "_presence", None)
        if stream is not None:
            stream.close()
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()

    def _post(self, path: str, obj: dict) -> tuple[int, dict]:
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.port}{path}", data=json.dumps(obj).encode("utf-8"),
            headers={"Content-Type": "application/json"}, method="POST")
        try:
            with self.opener.open(req) as r:
                return r.status, json.loads(r.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read().decode("utf-8"))

    def _state(self) -> dict:
        with self.opener.open(f"http://127.0.0.1:{self.port}/api/state") as r:
            return json.loads(r.read().decode("utf-8"))

    def test_a_new_run_offers_the_choice(self) -> None:
        state = self._state()
        self.assertFalse(state["pc"]["sheet_chosen"])
        choice = state["character_choice"]
        self.assertEqual(choice["template"], "percentile")
        self.assertEqual(len(choice["premades"]), 3)
        self.assertEqual(choice["written"]["name"], state["pc"]["name"])

    def test_a_premade_replaces_the_sheet_and_keeps_the_run(self) -> None:
        before = self._state()
        pc = self.app.engine._resolve(before["pc"]["id"])
        where = self.app.engine.campaign.current_location
        held = list(pc.data.get("inventory") or [])
        row = before["character_choice"]["premades"][0]
        code, state = self._post("/api/character/choose", {"mode": "premade", "id": row["id"]})
        self.assertEqual(code, 200, state)
        self.assertTrue(state["pc"]["sheet_chosen"])
        self.assertIsNone(state["character_choice"])
        self.assertEqual(state["pc"]["name"], row["name"])
        self.assertEqual(state["pc"]["characteristics"], row["sheet"]["characteristics"])
        self.assertEqual(state["pc"]["max_hp"], row["sheet"]["max_hp"])
        self.assertEqual(self.app.engine.campaign.current_location, where)
        pc = self.app.engine._resolve(pc.id)
        self.assertEqual(list(pc.data.get("inventory") or []), held)
        self.assertEqual(pc.data["sheet_source"], f"premade:{row['id']}")
        skill, value = max(row["sheet"]["skills"].items(), key=lambda kv: kv[1])
        from dmcore.engine import _rating
        self.assertEqual(_rating(pc, skill), value)
        code, again = self._post("/api/character/choose", {"mode": "written"})
        self.assertEqual(code, 400)

    def test_as_written_keeps_the_scenario_character(self) -> None:
        before = self._state()["pc"]
        code, state = self._post("/api/character/choose", {"mode": "written"})
        self.assertEqual(code, 200, state)
        self.assertEqual(state["pc"]["name"], before["name"])
        self.assertEqual(state["pc"]["skills"], before["skills"])
        self.assertIsNone(state["character_choice"])

    def test_a_built_character_must_pass_the_rules(self) -> None:
        code, state = self._post("/api/character/choose",
                                 {"mode": "build", "sheet": {"name": "Nobody"}})
        self.assertEqual(code, 400)
        self.assertFalse(state["state"]["pc"]["sheet_chosen"])
        draft = creation.catalog_drafts("coc7")[1]
        draft = {k: v for k, v in draft.items() if k != "id"}
        code, state = self._post("/api/character/check", {"sheet": draft, "rev": 4})
        self.assertEqual(code, 200)
        echoed = state["character_choice"]["draft"]
        self.assertEqual(echoed["rev"], 4)
        self.assertTrue(echoed["result"]["ok"], echoed["result"]["issues"])
        code, state = self._post("/api/character/choose", {"mode": "build", "sheet": draft})
        self.assertEqual(code, 200, state)
        self.assertEqual(state["pc"]["name"], draft["name"])
        self.assertEqual(state["pc"]["sheet_source"], "built")

    def test_a_roll_comes_back_in_the_draft(self) -> None:
        code, state = self._post("/api/character/check",
                                 {"sheet": {"name": "Rolled", "method": "roll"},
                                  "roll": "characteristics", "rev": 1})
        self.assertEqual(code, 200)
        draft = state["character_choice"]["draft"]
        self.assertTrue(draft["rolled"])
        self.assertEqual(draft["sheet"]["name"], "Rolled")
        self.assertEqual(len(draft["sheet"]["characteristics"]), 8)


class TestDiceboundChoice(TestCharacterChoice):
    scenario = "nightmare_dicebound.yaml"

    def test_a_new_run_offers_the_choice(self) -> None:
        choice = self._state()["character_choice"]
        self.assertEqual(choice["template"], "dicebound")
        self.assertEqual(len(choice["premades"]), 3)
        pc = self._state()["pc"]
        # Background must not leak onto the cast card as "concept".
        self.assertEqual(choice["written"]["name"], "Charles Mayhew")
        self.assertNotEqual(choice["written"]["concept"], pc.get("background") or "")
        self.assertLess(len(choice["written"]["concept"]), 120)

    def test_a_premade_replaces_the_sheet_and_keeps_the_run(self) -> None:
        row = self._state()["character_choice"]["premades"][0]
        code, state = self._post("/api/character/choose", {"mode": "premade", "id": row["id"]})
        self.assertEqual(code, 200, state)
        self.assertTrue(state["pc"]["dice_chosen"])
        self.assertTrue(state["pc"]["vitals_chosen"])
        self.assertEqual(state["pc"]["hp"], row["sheet"]["hp"])
        self.assertEqual([d["faces"] for d in state["pc"]["dice"]],
                         [d["faces"] for d in row["sheet"]["dice"]])

    def test_forging_opens_the_dice(self) -> None:
        code, state = self._post("/api/character/choose", {"mode": "forge"})
        self.assertEqual(code, 200, state)
        self.assertTrue(state["pc"]["sheet_chosen"])
        self.assertFalse(state["pc"]["dice_chosen"])

    def test_as_written_keeps_the_scenario_character(self) -> None:
        code, state = self._post("/api/character/choose", {"mode": "written"})
        self.assertEqual(code, 200, state)
        self.assertFalse(state["pc"]["dice_chosen"])

    def test_a_built_character_must_pass_the_rules(self) -> None:
        draft = {k: v for k, v in creation.catalog_drafts("dicebound")[0].items() if k != "id"}
        bad = dict(draft, hp=99)
        code, _ = self._post("/api/character/choose", {"mode": "build", "sheet": bad})
        self.assertEqual(code, 400)
        code, state = self._post("/api/character/choose", {"mode": "build", "sheet": draft})
        self.assertEqual(code, 200, state)

    def test_a_roll_comes_back_in_the_draft(self) -> None:
        pass


class TestRatingSpeciality(unittest.TestCase):
    def test_brawl_finds_fighting_brawl(self) -> None:
        from dmcore.engine import _rating
        from dmcore.state import Entity

        ent = Entity(id="pc", kind="pc", name="Pc",
                     data={"skills": {"Fighting (Brawl)": 55, "Dodge": 30}})
        self.assertEqual(_rating(ent, "Brawl"), 55)
        self.assertEqual(_rating(ent, "Dodge"), 30)
        self.assertEqual(_rating(ent, "Fighting (Brawl)"), 55)


if __name__ == "__main__":
    unittest.main()
