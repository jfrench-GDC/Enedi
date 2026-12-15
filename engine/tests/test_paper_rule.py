"""The page 109 search runs on the procedure host, without a family or a profile."""

import copy
import tempfile
import unittest
from pathlib import Path

from dmcore.paper_rule import (
    RULE,
    decision_complete,
    publish_rule,
    search_document,
)
from dmcore.procedures import ProcedureError, branch_from, construct, document, resume, run
from dmcore.runtime import Archive, Host


def _host(doc, name="search"):
    directory = tempfile.TemporaryDirectory()
    archive = Archive(str(Path(directory.name) / "procedures.sqlite"))
    published = publish_rule(doc, mode="adjudicated", ruleset_id=name)
    host = Host(archive, published, campaign_id=name)
    host._directory = directory
    return host


def _start(host, command_id="search"):
    return host.command({
        "command_id": command_id,
        "kind": "start",
        "procedure": "search",
        "seat": "ada",
        "inputs": {"insight": 1},
        "force": {"die": [3]},
    })


def _answer(host, difficulty, command_id):
    return host.command({
        "command_id": command_id,
        "kind": "answer",
        "seat": "gm",
        "choice": {"value": difficulty},
    })


def _pools(host, campaign="search", seat="ada"):
    values = host.archive.session(campaign)["session"]["values"]
    return values[f'["{seat}", "light"]'], values[f'["{seat}", "clue"]']


class PaperRuleTests(unittest.TestCase):
    def test_the_rule_is_a_version_one_procedure_with_an_open_difficulty(self):
        self.assertIn("The GM sets the difficulty.", RULE)
        doc = search_document()
        self.assertEqual(doc["version"], 1)
        self.assertEqual([row["id"] for row in doc["resources"]], ["light", "clue"])
        self.assertEqual(doc["sheet"]["stats"], ["Insight"])
        choice = next(step for step in doc["procedures"][0]["steps"] if step["op"] == "choice")
        self.assertNotIn("options", choice)
        self.assertEqual(choice["external"], {
            "domain": "integer",
            "audience": "gm",
            "timeout": "hold",
            "continuation": "resume",
        })
        self.assertTrue(decision_complete(choice))
        self.assertTrue(all(isinstance(value, str) for value in choice["external"].values()))
        self.assertNotIn("family", str(doc))

    def test_a_missing_difficulty_waits_and_does_not_hide_a_number(self):
        paused = run(search_document(), "search", {"insight": 1}, force={"die": [3]})
        self.assertEqual(paused["status"], "waiting_participant")
        self.assertEqual(paused["spent"], 1)
        self.assertEqual(paused["captures"]["die"]["faces"], [3])
        self.assertIsNone(paused["captures"]["die"].get("against"))
        self.assertNotIn("difficulty", paused["waiting"])
        self.assertTrue(all(
            isinstance(value, str) for value in paused["waiting"]["external"].values()
        ))
        frame = paused["session"]["frames"][0]
        self.assertEqual(frame["locals"]["total"], 4)
        self.assertNotIn("difficulty", frame["locals"])
        self.assertEqual(paused["values"]['["table", "light"]'], 0)
        self.assertEqual(paused["values"]['["table", "clue"]'], 0)
        held = resume(copy.deepcopy(paused), {"value": None})
        self.assertEqual(held["status"], "waiting_participant")
        self.assertEqual(held["values"]['["table", "clue"]'], 0)
        self.assertNotIn("difficulty", held["session"]["frames"][0]["locals"])

    def test_a_tie_awards_one_clue_and_a_miss_awards_none(self):
        paused = run(search_document(), "search", {"insight": 1}, force={"die": [3]})
        tied = branch_from(paused, {"value": 4})
        missed = branch_from(paused, {"value": 5})
        self.assertEqual(tied["outputs"], {"total": 4, "success": True, "clues": 1})
        self.assertEqual(missed["outputs"], {"total": 4, "success": False, "clues": 0})
        self.assertEqual(tied["spent"], 1)
        self.assertEqual(missed["spent"], 1)
        self.assertEqual(tied["values"]['["table", "light"]'], 0)
        self.assertEqual(tied["values"]['["table", "clue"]'], 1)
        self.assertEqual(missed["values"]['["table", "light"]'], 0)
        self.assertEqual(missed["values"]['["table", "clue"]'], 0)
        self.assertEqual(paused["values"]['["table", "clue"]'], 0)

    def test_gm_four_spends_once_and_awards_one_clue(self):
        host = _host(search_document())
        opened = _start(host)
        self.assertEqual(opened["status"], "waiting_participant")
        self.assertEqual(opened["spent"], 1)
        self.assertEqual(opened["values"]["total"], 4)
        self.assertNotIn("difficulty", opened["values"])
        done = _answer(host, 4, "gm-4")
        self.assertEqual(done["status"], "completed")
        self.assertEqual(done["outputs"], {"total": 4, "success": True, "clues": 1})
        self.assertEqual(done["spent"], 1)
        self.assertEqual(_pools(host), (0, 1))
        self.assertEqual(_answer(host, 4, "gm-4"), done)
        self.assertEqual(_start(host), opened)
        self.assertEqual(_pools(host), (0, 1))
        self.assertEqual(host.archive.counts()["commands"], 2)
        with self.assertRaises(ProcedureError):
            host.command({
                "command_id": "gm-4",
                "kind": "answer",
                "seat": "gm",
                "choice": {"value": 9},
            })
        self.assertEqual(_pools(host), (0, 1))
        reloaded = Host(host.archive, host.published, campaign_id="search")
        self.assertEqual(_answer(reloaded, 4, "gm-4"), done)
        self.assertEqual(_pools(reloaded), (0, 1))

    def test_gm_five_spends_once_and_awards_no_clue(self):
        host = _host(search_document(), "miss")
        opened = _start(host)
        self.assertEqual(opened["spent"], 1)
        done = _answer(host, 5, "gm-5")
        self.assertEqual(done["status"], "completed")
        self.assertEqual(done["outputs"], {"total": 4, "success": False, "clues": 0})
        self.assertEqual(done["spent"], 1)
        self.assertEqual(_pools(host, "miss"), (0, 0))
        self.assertEqual(_answer(host, 5, "gm-5"), done)
        reloaded = Host(host.archive, host.published, campaign_id="miss")
        self.assertEqual(_answer(reloaded, 5, "gm-5"), done)
        self.assertEqual(_pools(reloaded, "miss"), (0, 0))
        self.assertEqual(reloaded.archive.counts()["commands"], 2)

    def test_no_light_is_refused_and_the_refusal_does_not_spend_again(self):
        host = _host(search_document(light=0), "dark")
        refused = _start(host)
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(refused["spent"], 0)
        self.assertEqual(refused["outputs"], {})
        self.assertEqual(_pools(host, "dark"), (0, 0))
        self.assertEqual(_start(host), refused)
        reloaded = Host(host.archive, host.published, campaign_id="dark")
        self.assertEqual(_start(reloaded), refused)
        self.assertEqual(_pools(reloaded, "dark"), (0, 0))

    def test_automated_publication_is_refused_while_the_wait_is_external(self):
        automated = publish_rule(search_document(), mode="automated")
        self.assertFalse(automated["ok"])
        self.assertEqual(automated["reason"], "external")
        self.assertIsNone(automated["mode"])
        self.assertNotIn("digest", automated)
        adjudicated = publish_rule(search_document(), mode="adjudicated")
        self.assertTrue(adjudicated["ok"])
        self.assertEqual(adjudicated["mode"], "adjudicated")
        self.assertEqual(adjudicated["plan"]["document"]["version"], 1)

        incomplete = copy.deepcopy(search_document())
        choice = next(step for step in incomplete["procedures"][0]["steps"] if step["op"] == "choice")
        del choice["external"]["timeout"]
        self.assertFalse(decision_complete(choice))
        self.assertEqual(publish_rule(incomplete, mode="automated")["reason"], "external")
        refused = publish_rule(incomplete, mode="adjudicated")
        self.assertFalse(refused["ok"])
        self.assertEqual(refused["reason"], "incomplete")
        self.assertIsNone(refused["mode"])

        closed = document([construct(
            "note", "Note",
            [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
        )], revision="closed")
        published = publish_rule(closed, mode="automated", ruleset_id="closed")
        self.assertTrue(published["ok"])
        self.assertEqual(published["mode"], "automated")


if __name__ == "__main__":
    unittest.main()
