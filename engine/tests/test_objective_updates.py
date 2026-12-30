"""An aim can reword itself when a fact is learned (D-036).

The Bell's Red Requiem opens on "Find out where Jamerson was staying." Reading
the lodging receipt (which states the inn and the room) teaches
``lodging-address``, and the aim then reads "Find Inspector Jamerson at the
Harbour Inn, Room 3." Jamerson's letter never says where he is staying.
"""
import re

from dmcore.engine import Engine
from dmcore.provider import ScriptedProvider
from dmcore.session import Session
from dmcore.scenario import load_scenario

from ._util import BaseTest
from .test_dicebound import dock, go

AIM = "Find Jamerson's Lodgings"
BEFORE = "Find out where Jamerson was staying."
AFTER = "Find Inspector Jamerson at the Harbour Inn, Room 3."


def _aim(eng):
    return eng.campaign.objectives[AIM]


def _receipt_read(eng):
    go(eng, "the-causeway")
    eng.examine("pc", "rubbish-bin")
    eng.take("pc", "lodging-receipt")
    return eng.read("pc", "lodging-receipt")


class TestTheLetterKeepsHisLodgingsSecret(BaseTest):
    def test_the_letter_names_no_inn_room_or_floor(self):
        _, eng, _ = dock()
        letter = eng._world_item("jamersons-letter")
        body = str(letter.data.get("text") or "")
        for word in ("harbour inn", "room 3", "upper floor", "innkeeper", "inn,"):
            self.assertNotIn(word, body.lower(), word)
        self.assertNotRegex(body.lower(), r"\binn\b")
        self.assertIn("co-investigator", body)
        self.assertIn("find me", body.lower())
        self.assertIn("Minster-on-Sea", body)

    def test_nobody_says_where_he_stayed_before_the_receipt(self):
        sc, eng, _ = dock()
        for npc in sc.npcs.values():
            if npc.id in ("the-inn-keeper",):
                continue  # Craddock is at the inn; the player cannot reach him unled
            blob = " ".join([str(npc.data.get("knowledge") or ""), str(npc.data.get("lines") or "")])
            self.assertNotRegex(blob.lower(), r"harbour inn|room 3", npc.id)
        captain = " ".join(str(v) for v in sc.npcs["the-captain"].data.values()).lower()
        self.assertNotIn("inn", re.findall(r"\b\w+\b", captain))
        # The receipt's card on the ground does not give the room away either.
        go(eng, "the-causeway")
        eng.examine("pc", "rubbish-bin")
        found = str(eng._world_item("lodging-receipt").data.get("found") or "")
        self.assertNotRegex(found.lower(), r"harbour inn|room 3")


class TestTheAimRewordsOnTheReceipt(BaseTest):
    def test_it_opens_vague_and_names_the_inn_only_after_the_receipt_is_read(self):
        _, eng, _ = dock()
        self.assertEqual(_aim(eng)["description"], BEFORE)
        go(eng, "the-causeway")
        eng.examine("pc", "rubbish-bin")
        eng.take("pc", "lodging-receipt")  # found and pocketed, not yet read
        self.assertEqual(_aim(eng)["description"], BEFORE)
        out = eng.read("pc", "lodging-receipt")
        self.assertIn("Harbour Inn", out["note"])
        self.assertIn("lodging-address", out["learned"])
        self.assertEqual(_aim(eng)["description"], AFTER)
        update = [r for r in eng._results if r.get("kind") == "objective_update"]
        self.assertEqual(len(update), 1)
        self.assertEqual(update[0]["name"], AIM)
        self.assertEqual(update[0]["previous"], BEFORE)
        self.assertEqual(update[0]["description"], AFTER)
        self.assertEqual(_aim(eng)["status"], "open")

    def test_the_new_wording_is_in_the_gm_context_and_the_event_log(self):
        sc, eng, _ = dock()
        sess = Session(sc, eng, provider=ScriptedProvider(["Fog."]), manual=False)
        self.assertIn(BEFORE, sess.gm.context_block())
        self.assertNotIn("Harbour Inn", sess.gm.context_block())
        _receipt_read(eng)
        self.assertIn(AFTER, sess.gm.context_block())
        events = [e for e in eng.campaign.event_log if e.type == "objective_update"]
        self.assertEqual([e.payload["description"] for e in events], [AFTER])

    def test_it_survives_save_and_load(self):
        _, eng, store = dock()
        _receipt_read(eng)
        reloaded = store.load_campaign("test-camp")
        self.assertEqual(reloaded.objectives[AIM]["description"], AFTER)
        again = Engine(reloaded, store)
        self.assertEqual(again.campaign.objectives[AIM]["description"], AFTER)
        # The update list rides with the aim, so a resumed game can still reword.
        self.assertTrue(reloaded.objectives[AIM]["updates"])

    def test_a_replay_of_the_same_moves_gives_the_same_wording(self):
        words = []
        for _ in range(2):
            _, eng, _ = dock()
            self.assertEqual(_aim(eng)["description"], BEFORE)
            _receipt_read(eng)
            words.append(_aim(eng)["description"])
        self.assertEqual(words, [AFTER, AFTER])

    def test_reading_it_twice_rewords_once(self):
        _, eng, _ = dock()
        _receipt_read(eng)
        eng.read("pc", "lodging-receipt")
        self.assertEqual(len([r for r in eng._results if r.get("kind") == "objective_update"]), 1)

    def test_the_matchbook_does_not_reword_it(self):
        _, eng, _ = dock()
        eng.add_item("pc", "inn-matchbook")
        eng.read("pc", "inn-matchbook")
        self.assertEqual(_aim(eng)["description"], BEFORE)

    def test_a_finished_aim_keeps_the_words_it_ended_on(self):
        _, eng, _ = dock()
        _receipt_read(eng)
        eng._complete_objective(AIM)
        self.assertEqual(_aim(eng)["status"], "complete")
        self.assertEqual(_aim(eng)["description"], AFTER)
        # An aim already complete is not reworded by a later fact.
        meta = _aim(eng)
        meta["updates"] = [{"requires_fact": "lodging-trail", "description": "Changed."}]
        eng._reword_objectives(["lodging-trail"])
        self.assertEqual(_aim(eng)["description"], AFTER)

    def test_a_fact_learned_before_the_aim_text_is_read_still_applies(self):
        _, eng, _ = dock()
        pc = eng._resolve("pc")
        eng._impart_fact_id(pc, "lodging-address")
        eng._on_facts_learned(pc, ["lodging-address"])
        self.assertEqual(_aim(eng)["description"], AFTER)

    def test_describe_result_reads_as_the_new_objective(self):
        from dmcore.serve import describe_result
        _, eng, _ = dock()
        _receipt_read(eng)
        row = next(r for r in eng._results if r.get("kind") == "objective_update")
        self.assertEqual(describe_result(row), "Objective: " + AFTER)


class TestObjectiveUpdateValidation(BaseTest):
    def _scenario(self):
        return load_scenario("tests/python_games/scenarios/nightmare_dicebound.yaml")

    def test_the_bells_scenario_has_no_update_issues(self):
        issues = [i for i in self._scenario().validate() if "update" in i or "aim " in i]
        self.assertEqual(issues, [])

    def test_an_update_on_an_unknown_fact_is_an_error(self):
        sc = self._scenario()
        sc.objectives[0]["updates"][0]["requires_fact"] = "no-such-fact"
        self.assertTrue(any("unknown fact 'no-such-fact'" in i for i in sc.validate()))

    def test_an_update_nothing_teaches_warns(self):
        sc = self._scenario()
        sc.objectives[0]["updates"][0]["requires_fact"] = "evidence-warehouse-never"
        sc.facts.append({"id": "evidence-warehouse-never", "kind": "world", "known_by": [],
                         "text": "x"})
        issues = sc.validate()
        self.assertTrue(any(i.startswith("warning:") and "no item teaches" in i for i in issues))

    def test_an_update_without_wording_is_an_error(self):
        sc = self._scenario()
        sc.objectives[0]["updates"][0]["description"] = ""
        self.assertTrue(any("missing its fact or wording" in i for i in sc.validate()))

    def test_the_built_aim_carries_the_updates(self):
        meta = self._scenario().build_campaign("c").objectives[AIM]
        self.assertEqual(meta["updates"],
                         [{"requires_fact": "lodging-address", "description": AFTER}])
