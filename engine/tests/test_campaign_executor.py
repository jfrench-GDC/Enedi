"""A campaign keeps the procedure executor it started with.

A new campaign pins Rust when the core is installed, and Python otherwise.
Reloading does not switch that pin. An older save with no executor column, a
blank executor cell, or no ``procedure_state["executor"]`` stays on Python.
A campaign already pinned to Rust raises ``EXECUTOR_UNAVAILABLE`` when the
core is missing, and does not run on Python instead.
"""

import json
import sqlite3
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, procedure_play
from dmcore.contract import publish
from dmcore.engine import Engine, EngineError
from dmcore.procedure_play import pin
from dmcore.procedures import ProcedureError, construct, document
from dmcore.runtime import LIMITS, Archive, Host, _ensure_executor
from dmcore.state import Campaign, Entity, StateStore


def _document(*, player=False):
    mark = construct(
        "mark", "Mark",
        [{"op": "set", "name": "found", "type": "number", "value": {"lit": 1}}],
        outputs=[{"name": "found", "type": "number"}],
    )
    if player:
        mark["player_action"] = True
    return document([mark], revision="campaign-executor")


def _published(name):
    return publish(_document(), ruleset_id=name)


def _mark(host, command_id):
    return host.command({"command_id": command_id, "kind": "start", "procedure": "mark"})


def _other(executor):
    return core_bridge.PYTHON if executor == core_bridge.RUST else core_bridge.RUST


@contextmanager
def hide_rust_core():
    """Make ``import enedi_core`` fail, even when the module is already loaded."""
    import builtins
    import sys

    removed = {}
    for name in list(sys.modules):
        if name == "enedi_core" or name.startswith("enedi_core."):
            removed[name] = sys.modules.pop(name)
    real_import = builtins.__import__

    def guarded(name, globals=None, locals=None, fromlist=(), level=0):
        if str(name).split(".", 1)[0] == "enedi_core":
            raise ImportError("enedi_core is not installed")
        return real_import(name, globals, locals, fromlist, level)

    builtins.__import__ = guarded
    try:
        yield
    finally:
        builtins.__import__ = real_import
        sys.modules.update(removed)


class _Files:
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.stores = []

    def tearDown(self):
        for store in self.stores:
            try:
                store.conn.execute("SELECT 1")
            except sqlite3.ProgrammingError:
                continue
            store.close()

    def _open(self, path):
        """An archive whose file is released before the temporary folder goes away."""
        archive = Archive(path)
        self.addCleanup(self._close_conn, archive.conn)
        return archive

    @staticmethod
    def _close_conn(conn):
        try:
            conn.close()
        except sqlite3.Error:
            pass

    def _path(self, name):
        return str(Path(self.folder.name) / name)


class CampaignExecutorTests(_Files, unittest.TestCase):

    def _host(self, name, executor=None):
        published = _published(name)
        archive = self._open(self._path(name + ".sqlite"))
        kwargs = {} if executor is None else {"executor": executor}
        host = Host(archive, published, campaign_id=name, **kwargs)
        return host, published

    def _reopen(self, path, published, name, executor=None):
        archive = self._open(path)
        kwargs = {} if executor is None else {"executor": executor}
        return Host(archive, published, campaign_id=name, **kwargs)

    def test_a_new_campaign_stays_on_the_executor_it_started_with(self):
        chosen = core_bridge.for_new_campaign()
        host, published = self._host("new", chosen)
        self.assertEqual(host.executor, chosen)
        self.assertEqual(_mark(host, "open")["outputs"]["found"], 1)
        self.assertEqual(host.archive.session("new")["executor"], chosen)
        path = host.archive.conn.execute("PRAGMA database_list").fetchone()[2]
        host.archive.conn.close()

        again = self._reopen(path, published, "new")
        self.assertEqual(again.executor, chosen)
        with patch.object(core_bridge, "for_new_campaign", return_value=_other(chosen)):
            kept = self._reopen(path, published, "new")
            self.assertEqual(kept.executor, chosen)
            with self.assertRaises(ProcedureError):
                self._reopen(path, published, "new", _other(chosen))
            self.assertEqual(_mark(kept, "second")["outputs"]["found"], 1)
        self.assertEqual(kept.archive.session("new")["executor"], chosen)

    def test_a_python_save_is_not_moved_onto_rust(self):
        host, published = self._host("py", core_bridge.PYTHON)
        _mark(host, "open")
        path = host.archive.conn.execute("PRAGMA database_list").fetchone()[2]
        host.archive.conn.close()

        with patch.object(core_bridge, "for_new_campaign", return_value=core_bridge.RUST):
            again = self._reopen(path, published, "py")
            self.assertEqual(again.executor, core_bridge.PYTHON)
            with self.assertRaises(ProcedureError) as caught:
                self._reopen(path, published, "py", core_bridge.RUST)
            self.assertIn("python", str(caught.exception))
            self.assertEqual(_mark(again, "second")["outputs"]["found"], 1)
        self.assertEqual(again.archive.session("py")["executor"], core_bridge.PYTHON)

    def test_a_rust_save_is_not_moved_onto_python(self):
        if not core_bridge.rust_available():
            self.skipTest("the Rust core is not built")
        host, published = self._host("rs", core_bridge.RUST)
        self.assertEqual(_mark(host, "open")["outputs"]["found"], 1)
        path = host.archive.conn.execute("PRAGMA database_list").fetchone()[2]
        host.archive.conn.close()

        with patch.object(core_bridge, "for_new_campaign", return_value=core_bridge.PYTHON):
            again = self._reopen(path, published, "rs")
            self.assertEqual(again.executor, core_bridge.RUST)
            with self.assertRaises(ProcedureError) as caught:
                self._reopen(path, published, "rs", core_bridge.PYTHON)
            self.assertIn("rust", str(caught.exception))
            self.assertEqual(_mark(again, "second")["outputs"]["found"], 1)
        self.assertEqual(again.archive.session("rs")["executor"], core_bridge.RUST)

    def test_an_older_archive_without_an_executor_column_stays_on_python(self):
        published = _published("old")
        path = self._path("old.sqlite")
        conn = sqlite3.connect(path)
        conn.execute(
            """
            CREATE TABLE procedure_sessions (
                campaign_id TEXT PRIMARY KEY,
                digest TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                phase TEXT NOT NULL,
                session TEXT NOT NULL,
                random_state TEXT NOT NULL,
                budgets TEXT NOT NULL
            )
            """
        )
        conn.execute(
            """
            INSERT INTO procedure_sessions
                (campaign_id, digest, sequence, phase, session, random_state, budgets)
            VALUES (?, ?, 1, 'completed', '{}', '{}', ?)
            """,
            ("old", published["digest"], json.dumps(LIMITS)),
        )
        conn.commit()
        conn.close()

        archive = self._open(path)
        self.assertEqual(archive.session("old")["executor"], core_bridge.PYTHON)
        self.assertEqual(
            archive.conn.execute("SELECT executor FROM procedure_sessions").fetchone()[0],
            "python",
        )
        host = Host(archive, published, campaign_id="old")
        self.assertEqual(host.executor, core_bridge.PYTHON)
        with self.assertRaises(ProcedureError):
            Host(archive, published, campaign_id="old", executor=core_bridge.RUST)
        self.assertEqual(_mark(host, "next")["outputs"]["found"], 1)
        self.assertEqual(archive.session("old")["executor"], core_bridge.PYTHON)
        self.assertEqual(archive.session("old")["sequence"], 2)

    def test_a_blank_executor_cell_is_upgraded_to_python(self):
        published = _published("blank")
        path = self._path("blank.sqlite")
        conn = sqlite3.connect(path)
        conn.execute(
            """
            CREATE TABLE procedure_sessions (
                campaign_id TEXT PRIMARY KEY,
                digest TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                phase TEXT NOT NULL,
                session TEXT NOT NULL,
                random_state TEXT NOT NULL,
                budgets TEXT NOT NULL,
                executor TEXT
            )
            """
        )
        conn.execute(
            """
            INSERT INTO procedure_sessions
                (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
            VALUES (?, ?, 1, 'completed', '{}', '{}', ?, NULL)
            """,
            ("blank", published["digest"], json.dumps(LIMITS)),
        )
        conn.commit()
        conn.close()

        archive = self._open(path)
        self.assertEqual(
            archive.conn.execute("SELECT executor FROM procedure_sessions").fetchone()[0],
            "python",
        )
        host = Host(archive, published, campaign_id="blank")
        self.assertEqual(host.executor, core_bridge.PYTHON)
        with patch.object(core_bridge, "for_new_campaign", return_value=core_bridge.RUST):
            self.assertEqual(host.executor, core_bridge.PYTHON)
            self.assertEqual(_mark(host, "next")["outputs"]["found"], 1)
        self.assertEqual(archive.session("blank")["executor"], core_bridge.PYTHON)

    def test_an_older_campaign_database_without_an_executor_column_stays_on_python(self):
        published = _published("camp")
        path = self._path("camp.sqlite")
        conn = sqlite3.connect(path)
        conn.execute(
            """
            CREATE TABLE procedure_sessions (
                campaign_id TEXT PRIMARY KEY,
                digest TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                phase TEXT NOT NULL,
                session TEXT NOT NULL,
                random_state TEXT NOT NULL,
                budgets TEXT NOT NULL,
                claims TEXT NOT NULL DEFAULT '{}',
                effects TEXT NOT NULL DEFAULT '[]',
                epochs TEXT NOT NULL DEFAULT '{}'
            )
            """
        )
        conn.execute(
            """
            INSERT INTO procedure_sessions
                (campaign_id, digest, sequence, phase, session, random_state, budgets)
            VALUES (?, ?, 1, 'completed', '{}', '{}', ?)
            """,
            ("camp", published["digest"], json.dumps(LIMITS)),
        )
        conn.execute("PRAGMA user_version=3")
        conn.commit()
        conn.close()

        store = StateStore(path, enable_mirror=False)
        self.stores.append(store)
        self.assertEqual(
            store.conn.execute("SELECT executor FROM procedure_sessions").fetchone()[0],
            "python",
        )
        host = Host(Archive.on(store.conn), published, campaign_id="camp")
        self.assertEqual(host.executor, core_bridge.PYTHON)
        with self.assertRaises(ProcedureError):
            Host(Archive.on(store.conn), published, campaign_id="camp", executor=core_bridge.RUST)
        self.assertEqual(_mark(host, "next")["outputs"]["found"], 1)
        self.assertEqual(host.archive.session("camp")["executor"], core_bridge.PYTHON)

    def test_a_recorded_rust_row_is_not_rewritten_by_the_upgrade(self):
        path = self._path("kept.sqlite")
        conn = sqlite3.connect(path)
        conn.execute(
            """
            CREATE TABLE procedure_sessions (
                campaign_id TEXT PRIMARY KEY,
                digest TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                phase TEXT NOT NULL,
                session TEXT NOT NULL,
                random_state TEXT NOT NULL,
                budgets TEXT NOT NULL,
                executor TEXT NOT NULL DEFAULT 'python'
            )
            """
        )
        conn.execute(
            """
            INSERT INTO procedure_sessions
                (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
            VALUES ('kept', 'd', 1, 'completed', '{}', '{}', '{}', 'rust')
            """
        )
        conn.commit()
        _ensure_executor(conn)
        conn.commit()
        self.assertEqual(conn.execute("SELECT executor FROM procedure_sessions").fetchone()[0], "rust")
        conn.close()

    def test_a_rust_campaign_errors_when_the_core_is_missing(self):
        published = _published("pinned")
        path = self._path("pinned.sqlite")
        archive = self._open(path)
        archive.conn.execute(
            """
            INSERT INTO procedure_sessions
                (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
            VALUES (?, ?, 1, 'completed', '{}', '{}', ?, 'rust')
            """,
            ("pinned", published["digest"], json.dumps(LIMITS)),
        )
        archive.conn.commit()

        with hide_rust_core():
            self.assertFalse(core_bridge.rust_available())
            with self.assertRaises(ProcedureError):
                core_bridge.for_new_campaign()
            with self.assertRaises(ProcedureError) as caught:
                core_bridge.run(core_bridge.RUST, _document(), "mark")
            self.assertIn("EXECUTOR_UNAVAILABLE", str(caught.exception))
            with self.assertRaises(ProcedureError) as resumed:
                core_bridge.resume(core_bridge.RUST, {"session": {}}, {"option": "a"})
            self.assertIn("EXECUTOR_UNAVAILABLE", str(resumed.exception))

            host = Host(archive, published, campaign_id="pinned")
            self.assertEqual(host.executor, core_bridge.RUST)
            with self.assertRaises(ProcedureError) as played:
                _mark(host, "next")
            self.assertIn("EXECUTOR_UNAVAILABLE", str(played.exception))

        self.assertEqual(archive.session("pinned")["executor"], core_bridge.RUST)
        self.assertEqual(archive.session("pinned")["sequence"], 1)
        self.assertEqual(
            archive.conn.execute(
                "SELECT COUNT(*) FROM procedure_commands WHERE campaign_id = 'pinned'"
            ).fetchone()[0],
            0,
        )


class SeatedCampaignTests(_Files, unittest.TestCase):
    def _engine(self, procedure_state=None, name="seated"):
        doc = _document(player=True)
        campaign = Campaign(
            id=name,
            scenario_id="room",
            ruleset="p0-executor",
            runtime=pin(doc, doc["revision"]),
            entities={"pc": Entity("pc", "pc", "Charles", {"hp": 10})},
            procedure_state=dict(procedure_state or {}),
        )
        store = StateStore(self._path(name + ".sqlite"), enable_mirror=False)
        self.stores.append(store)
        store.save(campaign)
        return Engine(campaign, store=store), store

    def _reload(self, store, name="seated"):
        path = store.path
        store.close()
        opened = StateStore(path, enable_mirror=False)
        self.stores.append(opened)
        return Engine(opened.load_campaign(name), store=opened), opened

    def test_a_new_seated_campaign_pins_its_first_executor_and_a_reload_keeps_it(self):
        chosen = core_bridge.for_new_campaign()
        engine, store = self._engine()
        self.assertEqual(engine.campaign.procedure_state, {})
        self.assertEqual(procedure_play._campaign_executor(engine), chosen)
        procedure_play.perform(engine, "pc", "mark")
        self.assertEqual(engine.campaign.procedure_state["executor"], chosen)

        restored, _opened = self._reload(store)
        self.assertEqual(restored.campaign.procedure_state["executor"], chosen)
        with patch.object(core_bridge, "for_new_campaign", return_value=_other(chosen)):
            self.assertEqual(procedure_play._campaign_executor(restored), chosen)
            procedure_play.perform(restored, "pc", "mark")
        self.assertEqual(restored.campaign.procedure_state["executor"], chosen)

    def test_played_progress_without_an_executor_stays_on_python(self):
        engine, store = self._engine()
        procedure_play.perform(engine, "pc", "mark")
        state = dict(engine.campaign.procedure_state)
        self.assertTrue(state.get("done_procs"))
        state.pop("executor")
        engine.campaign.procedure_state = state
        store.save(engine.campaign)

        restored, _opened = self._reload(store)
        self.assertNotIn("executor", restored.campaign.procedure_state)
        with patch.object(core_bridge, "for_new_campaign", return_value=core_bridge.RUST):
            self.assertEqual(procedure_play._campaign_executor(restored), core_bridge.PYTHON)
            procedure_play.perform(restored, "pc", "mark")
        self.assertEqual(restored.campaign.procedure_state["executor"], core_bridge.PYTHON)

    def test_pending_progress_without_an_executor_stays_on_python(self):
        engine, _store = self._engine({
            "pending": {"decision": "d1", "actor": "pc"},
            "values": {},
            "done_procs": [],
        })
        with patch.object(core_bridge, "for_new_campaign", return_value=core_bridge.RUST):
            self.assertEqual(procedure_play._campaign_executor(engine), core_bridge.PYTHON)

    def test_a_rust_seated_campaign_errors_when_the_core_is_missing(self):
        engine, store = self._engine({"executor": core_bridge.RUST})
        restored, opened = self._reload(store)
        with hide_rust_core():
            with self.assertRaises(EngineError) as caught:
                procedure_play.perform(restored, "pc", "mark")
            self.assertIn("EXECUTOR_UNAVAILABLE", str(caught.exception))
        saved = opened.load_campaign("seated")
        self.assertEqual(saved.procedure_state.get("executor"), core_bridge.RUST)
        self.assertFalse(saved.procedure_state.get("done_procs"))

    def test_an_unknown_executor_is_rejected_and_its_pin_stays(self):
        """03. An unknown executor is refused and the saved pin stays."""
        engine, store = self._engine({"executor": "rust-9", "done_procs": ["mark"]})
        with self.assertRaises(EngineError) as caught:
            procedure_play.perform(engine, "pc", "mark")
        self.assertIn("EXECUTOR_INCOMPATIBLE", str(caught.exception))
        saved = store.load_campaign("seated")
        self.assertEqual(saved.procedure_state["executor"], "rust-9")
        self.assertEqual(saved.procedure_state["done_procs"], ["mark"])

    def test_replay_keeps_python_when_rust_becomes_the_default(self):
        engine, _store = self._engine({"executor": core_bridge.PYTHON, "done_procs": ["mark"]})
        fresh = Engine(Campaign(
            id="replay", scenario_id="room", ruleset="p0-executor",
            runtime=engine.campaign.runtime,
        ), store=None)
        with patch.object(core_bridge, "for_new_campaign", return_value=core_bridge.RUST):
            procedure_play.seed_replay_executor(fresh, engine.campaign)
            self.assertEqual(procedure_play._campaign_executor(fresh), core_bridge.PYTHON)
            self.assertEqual(fresh.campaign.procedure_state["executor"], core_bridge.PYTHON)

    def test_a_new_campaign_requires_rust_and_legacy_pins_stay(self):
        """R6. A new campaign requires Rust. A Python pin and played progress with no executor stay on Python. An unknown pin is refused."""
        self.assertEqual(core_bridge.for_new_campaign(), core_bridge.RUST)
        with hide_rust_core():
            with self.assertRaises(ProcedureError) as missing:
                core_bridge.for_new_campaign()
            self.assertIn("EXECUTOR_UNAVAILABLE", str(missing.exception))
            self.assertIn("a new campaign needs the Rust core", str(missing.exception))

        fresh, _fresh_store = self._engine(name="r6-new")
        self.assertEqual(procedure_play._campaign_executor(fresh), core_bridge.RUST)
        procedure_play.perform(fresh, "pc", "mark")
        self.assertEqual(fresh.campaign.procedure_state["executor"], core_bridge.RUST)

        pinned, _pinned_store = self._engine(
            {"executor": core_bridge.PYTHON, "done_procs": ["mark"]}, name="r6-python",
        )
        with patch.object(core_bridge, "for_new_campaign", return_value=core_bridge.RUST):
            self.assertEqual(procedure_play._campaign_executor(pinned), core_bridge.PYTHON)
            procedure_play.perform(pinned, "pc", "mark")
        self.assertEqual(pinned.campaign.procedure_state["executor"], core_bridge.PYTHON)

        played, played_store = self._engine(name="r6-played")
        procedure_play.perform(played, "pc", "mark")
        state = dict(played.campaign.procedure_state)
        self.assertTrue(state.get("done_procs"))
        state.pop("executor")
        played.campaign.procedure_state = state
        played_store.save(played.campaign)
        restored, _opened = self._reload(played_store, "r6-played")
        self.assertNotIn("executor", restored.campaign.procedure_state)
        with patch.object(core_bridge, "for_new_campaign", return_value=core_bridge.RUST):
            self.assertEqual(procedure_play._campaign_executor(restored), core_bridge.PYTHON)
            procedure_play.perform(restored, "pc", "mark")
        self.assertEqual(restored.campaign.procedure_state["executor"], core_bridge.PYTHON)

        unknown, unknown_store = self._engine(
            {"executor": "rust-9", "done_procs": ["mark"]}, name="r6-unknown",
        )
        with self.assertRaises(EngineError) as refused:
            procedure_play.perform(unknown, "pc", "mark")
        self.assertIn("EXECUTOR_INCOMPATIBLE", str(refused.exception))
        saved = unknown_store.load_campaign("r6-unknown")
        self.assertEqual(saved.procedure_state["executor"], "rust-9")
        self.assertEqual(saved.procedure_state["done_procs"], ["mark"])


if __name__ == "__main__":
    unittest.main()
