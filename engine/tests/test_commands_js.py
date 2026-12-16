"""The browser keeps a command id for every request that has not been answered."""
from __future__ import annotations

import shutil
import subprocess
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


class TestCommandIdentity(unittest.TestCase):
    @unittest.skipUnless(shutil.which("node"), "node is not installed")
    def test_outstanding_commands_keep_their_own_ids(self) -> None:
        run = subprocess.run(
            ["node", str(HERE / "js" / "commands.test.mjs")],
            capture_output=True, text=True, timeout=30,
        )
        self.assertEqual(run.returncode, 0, run.stderr or run.stdout)
