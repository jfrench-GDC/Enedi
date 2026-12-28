"""A fault in the host is never stored as a ruling, and one turn finishes before another reads it."""

import sqlite3
import unittest
from concurrent.futures import ThreadPoolExecutor
from threading import Event, RLock
from unittest.mock import patch

from dmcore import core_bridge
from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import replay_playthrough
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

from tests.test_m2_check_programs import CASES, scene

# One program check, one Frame check and one card action.
REQUESTS = {
    "dicebound": {"type": "check", "actor": "ada", "ability": "Test", "dc": CASES["dicebound"][0][1]},
    "quorum": {"type": "check", "actor": "ada", "ability": "Test", "dc": CASES["quorum"][0][1]},
    "lantern-struggle": {"type": "kernel_action", "actor": "ada", "action": "strike", "target": "bo"},
}


def _table(store, name):
    source = scene(name)
    campaign = Scenario.from_dict(source).build_campaign(name, seed=5)
    campaign.seed = 5
    campaign.deterministic = True
    campaign.play_source = "human"
    campaign.scenario_revision = store.upsert_scenario_version(name, source, source="play")
    store.create_campaign(campaign)
    return Engine(store.load_campaign(name), store=store)


class HostRecovery(unittest.TestCase):
    def test_a_command_works_once_the_missing_executor_is_back(self):
        for name, request in REQUESTS.items():
            with self.subTest(name=name), StateStore(enable_mirror=False) as store:
                engine = _table(store, name)
                request = dict(request, command_id="again")
                before = engine.campaign.state_signature()
                for _ in range(2):
                    with patch.object(core_bridge, "rust_available", return_value=False):
                        with self.assertRaisesRegex(EngineError, "EXECUTOR_UNAVAILABLE"):
                            execute_action(request, engine)
                    self.assertEqual(engine.campaign.state_signature(), before)
                    self.assertIsNone(store.seated_command(name, "again"))
                    self.assertEqual(store.load_action_log(name), [])
                engine = Engine(store.load_campaign(name), store=store)
                result = execute_action(request, engine)
                self.assertNotIn("duplicate", result)
                self.assertTrue(execute_action(request, engine)["duplicate"])
                self.assertEqual(len(store.load_action_log(name)), 1)
                replay = replay_playthrough(store, name)
                self.assertTrue(replay["ok"], replay)

    def test_a_ruling_is_still_stored_and_repeated(self):
        with StateStore(enable_mirror=False) as store:
            engine = _table(store, "dicebound")
            request = dict(REQUESTS["dicebound"], actor="absent", command_id="no")
            for _ in range(2):
                with self.assertRaises(EngineError):
                    execute_action(request, engine)
            self.assertFalse(store.seated_command("dicebound", "no")["result"]["ok"])
            self.assertEqual(len(store.load_action_log("dicebound")), 1)

    def test_only_a_cause_marks_a_refusal_as_the_hosts_fault(self):
        ruling = EngineError("EXECUTOR_UNAVAILABLE: words alone")
        self.assertFalse(core_bridge.host_unavailable(ruling))
        ruling.__cause__ = ValueError("wrapped")
        ruling.__cause__.__cause__ = core_bridge.ExecutorUnavailable("gone")
        self.assertTrue(core_bridge.host_unavailable(ruling))


class OneWriter(unittest.TestCase):
    CALLS = {
        "remember_seated_command": ("other", "kernel_action", "digest", {"ok": True}),
        "append_action": ({"type": "check"},),
        "load_action_log": (),
        "event_rows": (),
        "last_action_seq": (),
        "seated_command": ("other",),
    }

    def test_another_thread_waits_for_the_open_turn_and_never_sees_it_undone(self):
        for method, args in self.CALLS.items():
            with self.subTest(method=method), StateStore(enable_mirror=False) as store:
                _table(store, "dicebound")
                reached, lock = Event(), RLock()

                class Observed:
                    """Reports a thread that has to wait, so the test needs no sleep."""

                    def __enter__(self):
                        if not lock.acquire(blocking=False):
                            reached.set()
                            lock.acquire()

                    def __exit__(self, *exc):
                        lock.release()

                store._writer = Observed()
                with ThreadPoolExecutor(1) as pool:
                    with self.assertRaisesRegex(OSError, "turn failed"):
                        with store.transaction():
                            store.append_action("dicebound", {"type": "undone"})
                            peer = pool.submit(getattr(store, method), "dicebound", *args)
                            peer.add_done_callback(lambda _: reached.set())
                            self.assertTrue(reached.wait(5))
                            self.assertFalse(peer.done())
                            raise OSError("turn failed")
                    answer = peer.result(timeout=5)
                kinds = [row["spec"]["type"] for row in store.load_action_log("dicebound")]
                self.assertEqual(kinds, ["check"] if method == "append_action" else [])
                if method in ("load_action_log", "event_rows"):
                    self.assertEqual(answer, [])
                if method == "remember_seated_command":
                    self.assertEqual(store.seated_command("dicebound", "other")["digest"], "digest")
                    with self.assertRaises(sqlite3.IntegrityError):
                        store.remember_seated_command("dicebound", *args)


if __name__ == "__main__":
    unittest.main()
