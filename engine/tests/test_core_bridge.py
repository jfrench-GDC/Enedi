"""A campaign on the Rust core plays exactly like the same campaign on Python.

Skipped where the ``enedi_core`` module is not built. Build it with
``maturin develop --release -m core/Cargo.toml``.
"""

import tempfile
import unittest
from pathlib import Path

from dmcore import core_bridge
from dmcore.contract import digest_of
from dmcore.paper_rule import publish_rule, search_document
from dmcore.procedures import ProcedureError
from dmcore.runtime import Archive, Host


def _host(executor: str, name: str) -> Host:
    directory = tempfile.TemporaryDirectory()
    archive = Archive(str(Path(directory.name) / "procedures.sqlite"))
    published = publish_rule(search_document(), mode="adjudicated", ruleset_id=name)
    try:
        host = Host(archive, published, campaign_id=name, executor=executor)
    except Exception:
        archive.close()
        directory.cleanup()
        raise
    host._directory = directory
    return host


def _close_host(host: Host) -> None:
    host.archive.close()
    directory = getattr(host, "_directory", None)
    if directory is not None:
        directory.cleanup()


def _play(host: Host, difficulty: int) -> list:
    responses = [host.command({
        "command_id": "open", "kind": "start", "procedure": "search", "seat": "ada",
        "inputs": {"insight": 1}, "force": {"die": [3]},
    })]
    responses.append(host.command({
        "command_id": "rule", "kind": "answer", "seat": "gm", "choice": {"value": difficulty},
    }))
    stored = host.archive.session(host.campaign_id)
    return responses + [digest_of(stored["session"])]


class ExecutorChoiceTests(unittest.TestCase):
    def test_an_unknown_executor_is_refused(self):
        with self.assertRaises(ProcedureError):
            _host("lua", "nope")

    def test_a_new_host_uses_rust(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        archive = Archive(str(Path(directory.name) / "procedures.sqlite"))
        self.addCleanup(archive.close)
        published = publish_rule(search_document(), mode="adjudicated", ruleset_id="plain")
        host = Host(archive, published, campaign_id="plain")
        self.assertEqual(host.executor, core_bridge.RUST)

    def test_a_python_save_reopens_on_python(self):
        host = _host(core_bridge.PYTHON, "old")
        self.addCleanup(_close_host, host)
        _play(host, 4)
        again = Host(host.archive, host.published, campaign_id="old")
        self.assertEqual(again.executor, core_bridge.PYTHON)
        self.assertEqual(host.archive.session("old")["executor"], core_bridge.PYTHON)
        with self.assertRaises(ProcedureError):
            Host(host.archive, host.published, campaign_id="old", executor=core_bridge.RUST)

    @unittest.skipIf(core_bridge.rust_available(), "the Rust core is installed")
    def test_a_missing_core_is_an_error_not_a_fallback(self):
        # A file-backed archive needs the native store before a command can run.
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(RuntimeError, "needs the native store"):
                Archive(str(Path(directory) / "procedures.sqlite"))
        archive = Archive(":memory:")
        self.addCleanup(archive.close)
        published = publish_rule(search_document(), mode="adjudicated", ruleset_id="missing")
        host = Host(archive, published, campaign_id="missing", executor="rust")
        with self.assertRaises(ProcedureError):
            _play(host, 4)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustMatchesPythonTests(unittest.TestCase):
    def test_a_new_blank_campaign_uses_rust_and_a_reload_keeps_it(self):
        from dmcore.blank_play import LookTable
        table = LookTable(12)
        self.addCleanup(_close_host, table.host)
        self.assertEqual(table.host.executor, core_bridge.RUST)
        table.look()
        again = Host(table.host.archive, table.host.published, campaign_id="cp01")
        self.assertEqual(again.executor, core_bridge.RUST)
        self.assertEqual(table.host.archive.session("cp01")["executor"], core_bridge.RUST)
        with self.assertRaises(ProcedureError):
            Host(table.host.archive, table.host.published, campaign_id="cp01", executor=core_bridge.PYTHON)

    def test_manual_and_automated_match_python(self):
        """05. Automated, Assisted, Manual, and Adjudicated each run on the installed bridge."""
        from dmcore.procedures import construct, document
        body = construct(
            "wait", "Wait",
            [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}],
            outputs=[{"name": "n", "type": "number"}],
        )
        for level in ("manual", "assisted", "adjudicated", "automated"):
            body["automation_level"] = level
            doc = document([body], revision="auto")
            python = core_bridge.run(core_bridge.PYTHON, doc, "wait")
            rust = core_bridge.run(core_bridge.RUST, doc, "wait")
            self.assertEqual(rust["status"], python["status"], level)
            self.assertEqual(rust["reason"], python["reason"], level)
            self.assertEqual(rust["outputs"], python["outputs"], level)
            if level == "automated":
                continue
            self.assertTrue(str(python["status"]).startswith("waiting"), level)
            for key in ("kind", "prompt", "automation", "options", "participant"):
                self.assertEqual(rust["waiting"][key], python["waiting"][key], (level, key))
            python_done = core_bridge.resume(core_bridge.PYTHON, python, {"option": "proceed"})
            rust_done = core_bridge.resume(core_bridge.RUST, rust, {"option": "proceed"})
            self.assertEqual(rust_done["status"], "completed", level)
            self.assertEqual(rust_done["status"], python_done["status"], level)
            self.assertEqual(rust_done["outputs"], python_done["outputs"], level)
        del body["automation_level"]
        doc = document([body], revision="auto")
        python = core_bridge.run(core_bridge.PYTHON, doc, "wait")
        rust = core_bridge.run(core_bridge.RUST, doc, "wait")
        self.assertEqual(rust["status"], "completed")
        self.assertEqual(rust["status"], python["status"])
        self.assertEqual(rust["outputs"], python["outputs"])

    def test_the_paper_search_plays_the_same_on_both_executors(self):
        for difficulty in (4, 5):
            with self.subTest(difficulty=difficulty):
                python_host = _host("python", "py")
                rust_host = _host("rust", "rs")
                self.addCleanup(_close_host, python_host)
                self.addCleanup(_close_host, rust_host)
                python = _play(python_host, difficulty)
                rust = _play(rust_host, difficulty)
                self.assertEqual(rust, python)


if __name__ == "__main__":
    unittest.main()
