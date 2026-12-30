"""Live Frame, digest, personal draw, and lock recount on the seated route.

Python and Rust must seal the same non-ASCII Frame. Draw, shuffle, and search
must use a personal pile stored as actor/zone. Propose, cite, revise, and
pulse close change the Frame, clear seals, and recount matching. Lock
recounts drift instead of trusting a stale shared total. A refused action
leaves state unchanged.
"""

import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.blank_books import (
    quorum_drift_document, quorum_frame_document, quorum_retrieve_document, quorum_seal_document,
    quorum_win_document, relay_frame_document,
)
from tests.host import (
    compile_profile, Engine, EngineError, execute_action, FakeRoller, panel, replay_playthrough,
    run, Runner, Scenario, StateStore, systems,
)
from tests.steps import construct, digest_of, document


ADA_ROLE = "composer"
BO_ROLE = "scout"
MAX_DRIFT = 3


def _party():
    return [
        {
            "id": "ada", "name": "Ada", "hp": 10, "max_hp": 10,
            "role": ADA_ROLE, "attention": 5, "abilities": {"STR": 1},
        },
        {
            "id": "bo", "name": "Bo", "hp": 11, "max_hp": 11,
            "role": BO_ROLE, "attention": 5, "abilities": {"STR": 2},
        },
    ]


def _kept(result, resource, actor="ada"):
    values = result["values"]
    personal = f'["{actor}", "{resource}"]'
    if personal in values:
        return values[personal]
    return values[f'["shared", "{resource}"]']


def _current(engine, actor, resource):
    rows = panel(engine, engine.campaign.entities[actor])["resources"]
    return next(row["current"] for row in rows if row["id"] == resource)


def _personal_draw_document():
    draw = construct(
        "draw", "Draw",
        [{"op": "draw", "from": "stack", "to": "hand", "as": "drawn"}],
    )
    draw["player_action"] = True
    shuffle = construct(
        "shuffle", "Shuffle",
        [{"op": "shuffle", "zone": "hand", "into": "hand"}],
    )
    shuffle["player_action"] = True
    search = construct(
        "search", "Search",
        [{"op": "search", "zone": "stack", "card": "sounder", "as": "found"}],
    )
    search["player_action"] = True
    return document(
        [draw, shuffle, search],
        revision="m2-personal-draw",
        zones=[
            {"id": "stack", "initial": ["sounder", "lantern"],
             "owner": "personal", "visibility": "owner"},
            {"id": "hand", "initial": [],
             "owner": "personal", "visibility": "owner"},
        ],
        cards=[
            {"id": "sounder", "label": "Sounder"},
            {"id": "lantern", "label": "Lantern"},
        ],
    )


class WrittenWave5Live(unittest.TestCase):
    def test_non_ascii_frame_digest_matches_the_utf8_payload(self):
        doc = quorum_seal_document()
        doc["cards"][0]["text"] = "Café holds"
        digest = digest_of(doc, ["carrier"])
        sealed = run(doc, "seal", {}, actor="ada")
        self.assertEqual(sealed["status"], "completed")
        self.assertEqual(_kept(sealed, "sealed"), digest)
        self.assertNotEqual(
            digest,
            digest_of(quorum_seal_document(), ["carrier"]),
        )

    def test_a_frame_card_with_no_metadata_counts_as_ungrounded(self):
        missing = quorum_drift_document(ungrounded=1, peeked=0, max_drift=MAX_DRIFT)
        missing["cards"] = []
        drifted = run(missing, "drift", {}, actor="ada")
        self.assertEqual(drifted["status"], "completed")
        self.assertEqual(drifted["values"]['["shared", "drift"]'], 1)
        self.assertEqual(_kept(drifted, "drift_mark"), 1)

        grounded = quorum_drift_document(ungrounded=0, peeked=0, max_drift=MAX_DRIFT)
        held = run(grounded, "drift", {}, actor="ada")
        self.assertEqual(held["status"], "completed")
        self.assertEqual(held["values"]['["shared", "drift"]'], 0)

        win = quorum_win_document()
        win["cards"] = []
        runner = Runner(win)
        self.assertEqual(runner.start("seal", {}, actor="ada")["status"], "completed")
        self.assertEqual(runner.start("seal", {}, actor="bo")["status"], "completed")
        locked = runner.start("lock", {}, actor="ada")
        self.assertEqual(locked["status"], "refused")
        self.assertEqual(locked.get("reason"), "unavailable")
        self.assertEqual(_kept(locked, "locked"), 0)

    def test_personal_draw_shuffle_and_search_use_the_seat_pile(self):
        doc = _personal_draw_document()
        drawn = run(doc, "draw", {}, actor="ada")
        self.assertEqual(drawn["status"], "completed")
        self.assertEqual(drawn["zones"]["ada/hand"], ["sounder"])
        self.assertEqual(drawn["zones"]["hand"], ["sounder"])
        self.assertNotIn("bo/hand", drawn["zones"])

        searched = run(doc, "search", {}, actor="ada")
        self.assertEqual(searched["status"], "completed")
        self.assertEqual(searched["zones"]["ada/stack"], ["sounder", "lantern"])
        self.assertEqual(
            searched["session"]["projection"][0]["locals_meta"]["found"]["value"],
            "sounder",
        )

        held = copy.deepcopy(doc)
        held["zones"][0]["initial"] = []
        held["zones"][1]["initial"] = ["lantern", "sounder"]
        shuffled = run(held, "shuffle", {}, actor="ada")
        self.assertEqual(shuffled["status"], "completed")
        self.assertEqual(
            sorted(shuffled["zones"]["ada/hand"]),
            ["lantern", "sounder"],
        )
        self.assertEqual(
            sorted(shuffled["zones"]["hand"]),
            ["lantern", "sounder"],
        )

class RustWave5Live(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)

    def _open(self, campaign, doc, ruleset):
        systems.save_profile({
            "id": ruleset, "name": ruleset, "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        scene = {
            "id": campaign, "title": "Beacon", "ruleset": ruleset,
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": _party(),
        }
        built = Scenario.from_dict(scene).build_campaign(campaign, seed=7)
        built.seed = 7
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = self.store.upsert_scenario_version(
            campaign, scene, source="play",
        )
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=FakeRoller())

    def test_rust_and_python_seal_the_same_non_ascii_digest(self):
        doc = quorum_seal_document()
        doc["cards"][0]["text"] = "Café holds"
        digest = digest_of(doc, ["carrier"])
        python = run(doc, "seal", {}, actor="ada")
        rust = run(doc, "seal", {}, actor="ada")
        self.assertEqual(python["status"], "completed")
        self.assertEqual(rust["status"], "completed")
        self.assertEqual(_kept(python, "sealed"), digest)
        self.assertEqual(_kept(rust, "sealed"), digest)

        profile = {
            "id": "quorum-seal", "name": "Seal", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        }
        host = compile_profile(profile)
        self.assertTrue(host["ok"], host.get("diagnostics"))

    def test_rust_counts_a_frame_card_with_no_metadata_as_ungrounded(self):
        missing = quorum_drift_document(ungrounded=1, peeked=0, max_drift=MAX_DRIFT)
        missing["cards"] = []
        python = run(missing, "drift", {}, actor="ada")
        rust = run(missing, "drift", {}, actor="ada")
        self.assertEqual(python["status"], "completed")
        self.assertEqual(rust["status"], "completed")
        self.assertEqual(python["values"]['["shared", "drift"]'], 1)
        self.assertEqual(rust["values"]['["shared", "drift"]'], 1)
        self.assertEqual(_kept(rust, "drift_mark"), 1)

        grounded = quorum_drift_document(ungrounded=0, peeked=0, max_drift=MAX_DRIFT)
        held = run(grounded, "drift", {}, actor="ada")
        self.assertEqual(held["status"], "completed")
        self.assertEqual(held["values"]['["shared", "drift"]'], 0)

        win = quorum_win_document()
        win["cards"] = []
        engine = self._open("quorum-win-missing-meta", win, "quorum-win")
        sealed_ada = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "seal",
             "command_id": "seal-ada-missing"},
            engine,
        )
        self.assertEqual(sealed_ada["outcome"]["id"], "resolved")
        sealed_bo = execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "seal",
             "command_id": "seal-bo-missing"},
            engine,
        )
        self.assertEqual(sealed_bo["outcome"]["id"], "resolved")
        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "ada", "action": "lock",
                 "command_id": "lock-missing"},
                engine,
            )
        self.assertIn("Requirement not met", str(refused.exception))
        self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_current(engine, "ada", "locked"), 0)

    def test_rust_personal_draw_writes_the_seat_pile(self):
        doc = _personal_draw_document()
        rust = run(doc, "draw", {}, actor="ada")
        self.assertEqual(rust["status"], "completed")
        self.assertEqual(rust["zones"]["ada/hand"], ["sounder"])
        self.assertEqual(rust["zones"]["hand"], ["sounder"])
        searched = run(doc, "search", {}, actor="ada")
        self.assertEqual(searched["zones"]["ada/stack"], ["sounder", "lantern"])
        self.assertEqual(
            searched["session"]["projection"][0]["locals_meta"]["found"]["value"],
            "sounder",
        )
        held = copy.deepcopy(doc)
        held["zones"][0]["initial"] = []
        held["zones"][1]["initial"] = ["lantern", "sounder"]
        shuffled = run(held, "shuffle", {}, actor="ada")
        self.assertEqual(
            sorted(shuffled["zones"]["ada/hand"]),
            ["lantern", "sounder"],
        )

    def test_a_frame_campaign_proposes_cites_and_pulses_on_rust(self):
        engine = self._open("quorum-frame-rust", quorum_frame_document(), "quorum-frame")
        offer = next(
            row for row in panel(engine, engine.campaign.entities["ada"])["actions"]
            if row["id"] == "propose"
        )
        self.assertFalse(offer["blocked"])
        proposed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "propose",
             "command_id": "propose-ada"},
            engine,
        )
        self.assertEqual(proposed["outcome"]["id"], "resolved")
        self.assertEqual(
            engine.campaign.procedure_state["zones"].get("frame"),
            ["rumour"],
        )
        cited = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "cite",
             "command_id": "cite-ada"},
            engine,
        )
        self.assertEqual(cited["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "ada", "drift"), 0)

        execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "seal",
             "command_id": "seal-ada"},
            engine,
        )
        execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "seal",
             "command_id": "seal-bo"},
            engine,
        )
        self.assertEqual(_current(engine, "ada", "matching_seals"), 2)
        revised = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "revise",
             "command_id": "revise-ada"},
            engine,
        )
        self.assertEqual(revised["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "ada", "sealed"), 0)
        self.assertEqual(_current(engine, "bo", "sealed"), 0)
        self.assertEqual(_current(engine, "ada", "matching_seals"), 0)

        execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "seal",
             "command_id": "seal-ada-2"},
            engine,
        )
        execute_action(
            {"type": "kernel_action", "actor": "bo", "action": "seal",
             "command_id": "seal-bo-2"},
            engine,
        )
        pulsed = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "pulse",
             "command_id": "pulse-ada"},
            engine,
        )
        self.assertEqual(pulsed["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "ada", "locked"), 1)
        self.assertEqual(_current(engine, "ada", "won"), 1)
        self.assertEqual(_current(engine, "bo", "locked"), 0)

        before = engine.campaign.state_signature()
        with self.assertRaises(EngineError) as refused:
            execute_action(
                {"type": "kernel_action", "actor": "bo", "action": "pulse",
                 "target": "ada", "command_id": "pulse-aimed"},
                engine,
            )
        self.assertIn("yourself", str(refused.exception).lower())
        self.assertEqual(engine.campaign.state_signature(), before)

        replayed = replay_playthrough(self.store, engine.campaign.id)
        self.assertTrue(replayed["ok"], replayed.get("divergences"))

        restored = Engine(
            self.store.load_campaign(engine.campaign.id),
            store=self.store,
        )
        self.assertEqual(_current(restored, "ada", "locked"), 1)
        self.assertEqual(_current(restored, "bo", "locked"), 0)

    def test_relay_frame_uses_the_same_authored_ops(self):
        doc = relay_frame_document()
        self.assertEqual(doc["revision"], "m2-relay-frame")
        host = compile_profile({
            "id": "relay-frame", "name": "Frame", "family": "blank",
            "sheet": "written", "runtime_status": "procedures", "built_in": False,
            "procedures": doc,
        })
        self.assertTrue(host["ok"], host.get("diagnostics"))
        rust = run(doc, "propose", {}, actor="ada")
        self.assertEqual(rust["status"], "completed")
        self.assertEqual(rust["zones"]["frame"], ["rumour"])

    def test_authored_frame_document_uses_renamed_move_labels(self):
        shipped = quorum_frame_document()
        self.assertEqual(
            [(row["id"], row["label"]) for row in shipped["procedures"][:4]],
            [("propose", "Propose"), ("cite", "Cite"), ("revise", "Revise"), ("seal", "Seal")],
        )
        doc = quorum_frame_document(moves={
            "insert_warrant": ("lodge", "Lodge"),
            "add_cites": ("ground", "Ground"),
            "amend_warrant": ("rewrite", "Rewrite"),
            "seal_frame": ("bind", "Bind"),
        })
        self.assertEqual(
            [(row["id"], row["label"]) for row in doc["procedures"][:4]],
            [("lodge", "Lodge"), ("ground", "Ground"), ("rewrite", "Rewrite"), ("bind", "Bind")],
        )
        runner = Runner(doc)
        proposed = runner.start("lodge", {}, actor="ada")
        self.assertEqual(proposed["status"], "completed")
        self.assertEqual(proposed["zones"]["frame"], ["rumour"])
        cited = runner.start("ground", {}, actor="ada")
        self.assertEqual(cited["status"], "completed")
        revised = runner.start("rewrite", {}, actor="ada")
        self.assertEqual(revised["status"], "completed")
        sealed = runner.start("bind", {}, actor="ada")
        self.assertEqual(sealed["status"], "completed")
        with self.assertRaisesRegex(EngineError, "missing reference propose"):
            runner.start("propose", {}, actor="ada")
        retrieve = quorum_retrieve_document(move_id="fetch", label="Fetch")
        self.assertEqual(retrieve["procedures"][0]["id"], "fetch")
        self.assertEqual(retrieve["procedures"][0]["label"], "Fetch")
        seal = quorum_seal_document(move_id="bind", label="Bind")
        self.assertEqual(seal["procedures"][0]["id"], "bind")
        self.assertEqual(seal["procedures"][0]["label"], "Bind")

    def test_lock_recounts_stale_drift_on_a_rust_campaign(self):
        digest = digest_of(quorum_win_document(), ["carrier"])
        engine = self._open(
            "quorum-win-recount",
            quorum_win_document(sealed=digest, matching_seals=2, drift=MAX_DRIFT),
            "quorum-win",
        )
        self.assertEqual(_current(engine, "ada", "drift"), MAX_DRIFT)
        locked = execute_action(
            {"type": "kernel_action", "actor": "ada", "action": "lock",
             "command_id": "lock-recount"},
            engine,
        )
        self.assertEqual(locked["outcome"]["id"], "resolved")
        self.assertEqual(_current(engine, "ada", "drift"), 0)
        self.assertEqual(_current(engine, "ada", "locked"), 1)
        self.assertEqual(_current(engine, "bo", "locked"), 0)
