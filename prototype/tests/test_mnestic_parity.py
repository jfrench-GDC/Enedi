"""Mnestic dual-write parity: Datalog evidence matches the Python walk."""
from __future__ import annotations

import os
import tempfile
import unittest

from dmcore.graph import evidence, index_world, sync_perception
from dmcore.mnestic_store import mnestic_available, open_mirror
from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app

HERE = os.path.dirname(__file__)
DOCK = os.path.join(HERE, "..", "scenarios", "nightmare_dicebound.yaml")
TOKEN = "mnestic-test"


@unittest.skipUnless(mnestic_available(), "mnestic not installed")
class TestMnesticParity(unittest.TestCase):
    def _app(self, db: str = ":memory:"):
        return build_app(
            DOCK, db=db, campaign_id="mnestic-parity",
            provider=ScriptedProvider(["The fog holds."]),
            seed=1, token=TOKEN,
        )

    def _sync(self, eng) -> None:
        index_world(eng.campaign)
        for e in eng.campaign.entities.values():
            if e.kind in ("pc", "npc"):
                sync_perception(eng.campaign, e.id)
        if eng.store is not None:
            eng.store.save(eng.campaign)

    def test_pc_evidence_matches_python_walk_at_forge(self) -> None:
        app = self._app()
        try:
            self._sync(app.engine)
            c = app.engine.campaign
            mirror = app.store.mirror
            self.assertTrue(mirror.ok)
            py = evidence(c, "pc", mirror=None)
            mz = mirror.evidence(c.id, "pc")
            self.assertEqual(py, mz)
        finally:
            app.store.close()

    def test_evidence_stays_in_parity_after_talk_and_read(self) -> None:
        app = self._app()
        try:
            app.turn("What do you mean the bell?")
            ok, err = app.read("jamersons-letter")
            self.assertTrue(ok, err)
            self._sync(app.engine)
            c = app.engine.campaign
            mirror = app.store.mirror
            for who in ("pc", "the-captain"):
                py = evidence(c, who, mirror=None)
                mz = mirror.evidence(c.id, who)
                self.assertEqual(py, mz, f"mismatch for {who}: py={py!r} mz={mz!r}")
        finally:
            app.store.close()

    def test_skiffman_may_say_is_ferry_ceiling_not_bell_prison(self) -> None:
        app = self._app()
        try:
            self._sync(app.engine)
            lines = app.store.mirror.npc_may_say(app.engine.campaign.id, "the-captain")
            blob = " ".join(lines).lower()
            self.assertTrue(any("fog is not weather" in line.lower() for line in lines), lines)
            self.assertTrue(any("jamerson" in line.lower() for line in lines), lines)
            self.assertNotIn("prison", blob)
            self.assertNotIn("abomination", blob)
            self.assertNotIn("made king", blob)
        finally:
            app.store.close()

    def test_reopen_mnestic_file_keeps_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            db = os.path.join(tmp, "camp.sqlite")
            app = self._app(db=db)
            try:
                self._sync(app.engine)
                cid = app.engine.campaign.id
                before = app.store.mirror.evidence(cid, "pc")
                self.assertTrue(before)
                mpath = app.store.path + ".mnestic.db"
            finally:
                app.store.close()
            again = open_mirror(mpath)
            try:
                self.assertTrue(again.ok)
                after = again.evidence(cid, "pc")
                self.assertEqual(before, after)
            finally:
                again.close()


if __name__ == "__main__":
    unittest.main()
