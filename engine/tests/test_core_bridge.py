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
    host = Host(archive, published, campaign_id=name, executor=executor)
    host._directory = directory
    return host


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

    @unittest.skipIf(core_bridge.rust_available(), "the Rust core is installed")
    def test_a_missing_core_is_an_error_not_a_fallback(self):
        host = _host("rust", "missing")
        with self.assertRaises(ProcedureError):
            _play(host, 4)


@unittest.skipUnless(core_bridge.rust_available(), "the Rust core is not built")
class RustMatchesPythonTests(unittest.TestCase):
    def test_the_paper_search_plays_the_same_on_both_executors(self):
        for difficulty in (4, 5):
            with self.subTest(difficulty=difficulty):
                python = _play(_host("python", "py"), difficulty)
                rust = _play(_host("rust", "rs"), difficulty)
                self.assertEqual(rust, python)


if __name__ == "__main__":
    unittest.main()
