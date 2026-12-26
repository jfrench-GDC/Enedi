"""Every ruleset publishes the procedures its engine already runs."""

import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from dmcore.engines import brp, fate, fifth, fitd
from dmcore.gate import Gate
from dmcore.procedures import _sample_inputs, diagnose, dispatch, run
from dmcore.procedure_sets import parts
from dmcore.rules import resolve_attack, resolve_check
from dmcore.systems import list_profiles, profile_for, save_profile
import dmcore.systems as systems


_BLANK = {"deathtodice", "ui-smoke-rites"}


def _run(doc, procedure, inputs, faces):
    return run(doc, procedure, inputs, seed=1, force={"die": list(faces)})


class TestEveryRuleset(unittest.TestCase):
    def test_each_ruleset_is_complete_or_has_no_rules_to_run(self):
        seen = set()
        for profile in list_profiles():
            seen.add(profile["id"])
            doc = profile.get("procedures")
            family = profile.get("family")
            kernels = profile.get("kernels") if isinstance(profile.get("kernels"), dict) else None
            if profile["id"] in _BLANK:
                self.assertIsNone(doc, profile["id"])
                self.assertEqual(profile["runtime_status"], "book_only")
                continue
            self.assertIsInstance(doc, dict, profile["id"])
            problems = diagnose(doc)
            self.assertEqual(problems, [], f"{profile['id']}: {problems[:4]}")
            self.assertTrue(doc.get("procedures"), profile["id"])
            if family == "storyteller":
                self.assertEqual(doc["procedures"][0]["id"], "check")
            if profile["id"] in systems.PROFILES:
                self.assertEqual(profile["runtime_status"], "builtin", profile["id"])
            elif kernels and kernels.get("host") == "pool_spend_roll":
                self.assertEqual(profile["runtime_status"], "procedures", profile["id"])
            elif kernels:
                self.assertEqual(profile["runtime_status"], "declarative", profile["id"])
            elif profile["runtime_status"] == "authored":
                self.assertTrue(profile["engine"], profile["id"])
        self.assertIn("dicebound", seen)
        self.assertIn("lantern-struggle", seen)
        self.assertIn("year-zero", seen)
        self.assertIn("relay-compact", seen)

    def test_try_it_can_run_every_procedure(self):
        problems = []
        for profile in list_profiles():
            doc = profile.get("procedures")
            if not isinstance(doc, dict):
                continue
            for proc in doc["procedures"]:
                try:
                    if proc.get("target") == "other_actor":
                        starts = {}
                        for zone in doc.get("zones") or []:
                            if isinstance(zone, dict):
                                starts.update(zone.get("starts") or {})
                        actors = [name for name in starts if name]
                        actor = actors[0] if actors else "pc"
                        target = next((name for name in actors if name != actor), "mark")
                        sampled = dispatch({
                            "command": "sample",
                            "document": doc,
                            "procedure": proc["id"],
                            "actor": actor,
                            "seat": actor,
                            "target": target,
                            "seed": 1,
                            "force": {"die": [6, 6, 6, 6, 6, 6, 6, 6]},
                        })
                        result = sampled.get("result") or {}
                        if sampled.get("diagnostics"):
                            problems.append(
                                f"{profile['id']}.{proc['id']}: {sampled['diagnostics']}"
                            )
                            continue
                    else:
                        result = run(
                            doc, proc["id"], _sample_inputs(doc, proc["id"]), seed=1,
                            force={"die": [6, 6, 6, 6, 6, 6, 6, 6]},
                        )
                except Exception as exc:
                    problems.append(f"{profile['id']}.{proc['id']}: {type(exc).__name__}: {exc}")
                    continue
                if result.get("status") != "completed":
                    problems.append(f"{profile['id']}.{proc['id']}: {result.get('status')}")
        self.assertEqual(problems, [])

    def test_generated_procedures_do_not_become_the_saved_runtime(self):
        with tempfile.TemporaryDirectory() as tmp:
            with mock.patch.object(systems, "OVERLAY_DIR", Path(tmp)):
                made = save_profile({"name": "Dock Copy", "family": "dicebound"})
                self.assertFalse(made["engine"])
                self.assertEqual(made["runtime_status"], "book_only")
                self.assertEqual(made["procedures"]["revision"], "dicebound-full-1")
                again = save_profile(made)
                self.assertFalse(again["engine"])
                self.assertEqual(again["runtime_status"], "book_only")
                stored = Path(tmp, f"{made['id']}.json").read_text()
                self.assertNotIn('"procedures"', stored)


class TestDicebound(unittest.TestCase):
    def setUp(self):
        self.doc = profile_for("dicebound")["procedures"]

    def test_gate_matches_the_table(self):
        gate = Gate(base=12, ability="Vision", tag="cut", proficiency=2, partial=3)
        for face in (10, 20, 1):
            result = _run(self.doc, "gate", {
                "dc": 12, "proficiency": 2, "partial": 3, "ability": "Vision", "tag": "cut",
            }, [face])
            out = gate.resolve(face)
            self.assertEqual(result["outputs"]["success"], out.outcome in ("crit", "success", "partial"))
            self.assertEqual(result["outputs"]["total"], out.total)
            self.assertEqual(result["outputs"]["margin"], out.total - out.dc)
        self.assertEqual(gate.resolve(20).outcome, "crit")
        self.assertTrue(_run(self.doc, "gate", {
            "dc": 12, "proficiency": 2, "partial": 3, "ability": "Vision", "tag": "cut",
        }, [20])["outputs"]["success"])

    def test_plain_check_and_boss_table(self):
        result = _run(self.doc, "check", {"modifier": 2, "dc": 15}, [10])
        success, total, margin, _level = parts(resolve_check(10, 2, 15))
        self.assertEqual(result["outputs"]["total"], total)
        self.assertEqual(result["outputs"]["success"], success)
        self.assertEqual(result["outputs"]["margin"], margin)
        boss = _run(self.doc, "boss_attack", {"to_hit": 2, "ac": 12}, [8, 15])
        blown = resolve_attack(15, 2, 12)
        self.assertEqual(boss["outputs"]["success"], blown.hit)
        self.assertEqual(boss["outputs"]["total"], blown.total)
        self.assertEqual(boss["outputs"]["margin"], blown.total - blown.ac)
        self.assertEqual(boss["outputs"]["table"], 23)

    def test_opening_the_pool_counts_the_shown_faces(self):
        result = run(self.doc, "open_pool", {"brawn": 3, "finesse": 0, "vision": 2, "insight": 1})
        self.assertEqual(result["status"], "completed")
        self.assertEqual(result["values"]['["table", "brawn"]'], 3)
        self.assertEqual(result["values"]['["table", "vision"]'], 2)

    def test_the_recorded_pool_stays_when_a_face_is_edited(self):
        recorded = dispatch({
            "command": "sample", "ruleset": "dicebound",
            "procedure": "open_pool", "fixture": "shown-faces",
        })
        self.assertEqual(recorded["fixture"]["label"], "Recorded")
        self.assertEqual(
            recorded["fixture"]["inputs"],
            {"brawn": 3, "finesse": 0, "vision": 2, "insight": 1},
        )
        self.assertEqual(recorded["result"]["pool"], {
            "brawn": 3, "finesse": 0, "vision": 2, "insight": 1,
        })
        draft = dispatch({
            "command": "sample", "ruleset": "dicebound", "document": self.doc,
            "procedure": "open_pool",
            "inputs": {"brawn": 2, "finesse": 0, "vision": 2, "insight": 1},
        })
        self.assertNotIn("fixture", draft)
        self.assertEqual(draft["result"]["pool"]["brawn"], 2)
        self.assertEqual(draft["result"]["pool"]["vision"], 2)
        self.assertEqual(draft["result"]["pool"]["finesse"], 0)
        again = dispatch({
            "command": "sample", "ruleset": "dicebound",
            "procedure": "open_pool", "fixture": "shown-faces",
        })
        self.assertEqual(again["result"]["pool"]["brawn"], 3)
        self.assertEqual(again["fixture"]["inputs"]["brawn"], 3)


class TestEnginesMatch(unittest.TestCase):
    def test_brp_check_is_the_percentile_grade(self):
        doc = profile_for("coc7")["procedures"]
        result = _run(doc, "check", {"value": 50, "difficulty": "regular"}, [40])
        success, total, margin, _level = parts(brp.resolve(40, 50, "regular"))
        self.assertEqual(result["outputs"]["success"], success)
        self.assertEqual(result["outputs"]["total"], total)
        self.assertEqual(result["outputs"]["margin"], margin)

    def test_fifth_natural_20_and_fitd_critical_and_fate_faces(self):
        fifth_doc = profile_for("fifth")["procedures"]
        rolled = _run(fifth_doc, "attack", {"modifier": 5, "ac": 18}, [20])
        success, total, margin, _level = parts(fifth.attack(20, 5, 18))
        self.assertTrue(rolled["outputs"]["success"])
        self.assertEqual(rolled["outputs"]["total"], total)
        self.assertEqual(rolled["outputs"]["margin"], margin)
        fitd_doc = profile_for("fitd")["procedures"]
        action = _run(fitd_doc, "action", {
            "dice": 2, "rating": 2, "extra": 0, "position": "risky", "effect": "standard",
        }, [6, 6])
        success, total, margin, level = parts(fitd.action_roll([6, 6], rating=2, position="risky", effect="standard"))
        self.assertEqual(action["outputs"]["success"], success)
        self.assertEqual(action["outputs"]["total"], total)
        self.assertEqual(level, "critical")
        fate_doc = profile_for("fate")["procedures"]
        fudge = _run(fate_doc, "roll", {"skill": 2, "opposition": 2}, [1, 2, 3, 3])
        success, total, margin, _level = parts(fate.resolve([-1, 0, 1, 1], 2, 2))
        self.assertEqual(fudge["outputs"]["success"], success)
        self.assertEqual(fudge["outputs"]["total"], total)
        self.assertEqual(fudge["outputs"]["margin"], margin)
        tokens = profile_for("contextbound")["procedures"]
        self.assertEqual(tokens["resources"][0]["label"], "Tokens")

    def test_pool_push_marks_attribute_damage(self):
        doc = profile_for("year-zero")["procedures"]
        result = _run(doc, "push", {"dice": 2, "kept": 1}, [1, 6])
        self.assertEqual(result["status"], "completed")
        self.assertGreaterEqual(result["outputs"]["total"], 2)
        self.assertEqual(result["values"]['["track", "attribute_damage"]'], 1)

    def test_quorum_and_relay_do_not_share_a_price(self):
        quorum = {row["id"]: row for row in profile_for("quorum")["procedures"]["procedures"]}
        relay = {row["id"]: row for row in profile_for("relay-compact")["procedures"]["procedures"]}
        self.assertEqual(quorum["propose"]["cost"][0]["amount"], 1)
        self.assertEqual(relay["propose"]["cost"][0]["amount"], 3)
        self.assertEqual(quorum["retrieve"]["cost"][0]["amount"], 1)
        self.assertEqual(relay["retrieve"]["cost"][0]["amount"], 2)
        self.assertIn("retrieve_scout", quorum)
        self.assertTrue(quorum["seal_rule"])
        lost = run(profile_for("quorum")["procedures"], "cell_failed", {"drift": 3, "ticks": 4})
        self.assertTrue(lost["outputs"]["lost"])
        holding = run(profile_for("relay-compact")["procedures"], "cell_failed", {"drift": 1, "ticks": 4})
        self.assertFalse(holding["outputs"]["lost"])
        relay_lost = run(profile_for("relay-compact")["procedures"], "cell_failed", {"drift": 2, "ticks": 4})
        self.assertTrue(relay_lost["outputs"]["lost"])

    def test_storyteller_keeps_check_first_and_adds_the_rest(self):
        doc = profile_for("world-of-darkness")["procedures"]
        ids = [row["id"] for row in doc["procedures"]]
        self.assertEqual(ids[0], "check")
        for name in ("attack", "humanity", "willpower", "initiative", "health", "soak",
                     "pool", "willpower_spend"):
            self.assertIn(name, ids)
        humanity = run(doc, "humanity", {"conscience": 3, "self_control": 4})
        self.assertEqual(humanity["outputs"]["humanity"], 7)

    def test_lantern_struggle_is_its_kernel(self):
        doc = profile_for("lantern-struggle")["procedures"]
        ids = [row["id"] for row in doc["procedures"]]
        self.assertIn("strike", ids)
        self.assertIn("survey", ids)
        self.assertIn("interpret", ids)
        self.assertIn("unravel", ids)
        interpret = next(row for row in doc["procedures"] if row["id"] == "interpret")
        self.assertEqual(interpret["target"], "other_actor")
        self.assertEqual(interpret["steps"][0]["op"], "move")
        self.assertEqual(interpret["steps"][1]["op"], "compare")
        self.assertEqual(interpret["steps"][1]["right"]["ref"], "aim.zone.hand")
        survey = _run(doc, "survey", {}, [1])
        self.assertEqual(survey["status"], "completed")
        refresh = _run(doc, "refresh", {}, [])
        self.assertEqual(refresh["status"], "completed")

    def test_the_studio_shelf_lists_the_procedures(self):
        studio = Path(__file__).resolve().parents[2] / "studio"
        sys.path.insert(0, str(studio))
        from build_catalog import project
        profile = profile_for("dicebound", book=True)
        book = project(profile, {})
        self.assertEqual(book["mechanics"]["procedures"]["revision"], "dicebound-full-1")
        self.assertIn("gate", [row["id"] for row in book["mechanics"]["procedures"]["procedures"]])
        blank = project(profile_for("deathtodice", book=True), {})
        self.assertNotIn("procedures", blank["mechanics"])


class TestProcedureGroups(unittest.TestCase):
    """The Engine page files and describes procedures from the document itself."""

    def test_every_generated_procedure_has_a_group(self):
        from dmcore import procedures
        checked = 0
        for ruleset in systems.PROFILES:
            document = profile_for(ruleset).get("procedures")
            if not document:
                continue
            procedures.normalize(document)
            for proc in document["procedures"]:
                checked += 1
                self.assertTrue(proc["group"].strip(), (ruleset, proc["id"]))
        self.assertGreater(checked, 150)

    def test_dicebound_groups_and_when_lines(self):
        rows = {p["id"]: p for p in profile_for("dicebound")["procedures"]["procedures"]}
        self.assertEqual(rows["counter"]["group"], "Combat")
        self.assertEqual(rows["check"]["group"], "Rounds and resolution")
        self.assertTrue(rows["counter"]["when"])

    def test_an_authors_group_and_when_are_kept_and_must_be_text(self):
        from dmcore import procedure_sets, procedures
        doc = procedure_sets.annotate({"procedures": [
            {"id": "check", "label": "Check", "group": "My group", "when": "Mine", "steps": []}]})
        self.assertEqual(doc["procedures"][0]["group"], "My group")
        self.assertEqual(doc["procedures"][0]["when"], "Mine")
        bad = {"version": 1, "revision": "x", "procedures": [
            {"id": "a", "label": "A", "group": 3, "steps": []}]}
        with self.assertRaises(procedures.ProcedureError):
            procedures.normalize(bad)


if __name__ == "__main__":
    unittest.main()
