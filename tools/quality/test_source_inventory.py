"""A source listing names unclassified Python and Node paths and approves none.

This does not close M8, and it does not wire the agent gate.
"""

import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

from tools.quality.source_inventory import inventory, main

_UNSEEN = [
    "this listing does not record supported profiles, migrated callers, test results, or skipped cases",
    "this listing does not decide whether a browser script depends on Node",
    "this listing does not read a release artefact",
    "this listing is not wired into the agent gate",
    "an empty finding list leaves the distribution unsigned",
]


def _tree(root: Path) -> None:
    (root / "core" / "src").mkdir(parents=True)
    (root / "core" / "src" / "lib.rs").write_text("fn main() {}\n")
    (root / "notes.md").write_text("notes\n")


class SourceInventory(unittest.TestCase):
    def test_a_python_file_and_a_node_manifest_are_unclassified(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _tree(root)
            script = root / "engine" / "dmcore" / "engine.py"
            script.parent.mkdir(parents=True)
            script.write_text("print('play')\n")
            (root / "platform" / "functions" / "shop").mkdir(parents=True)
            (root / "platform" / "functions" / "shop" / "package.json").write_text("{}\n")
            payload = inventory(root, "abc123")
        self.assertEqual(
            payload["findings"],
            [
                "unclassified executable path: engine/dmcore/engine.py",
                "unclassified executable path: platform/functions/shop/package.json",
            ],
        )
        self.assertEqual(payload["allowed_interoperation"], [])
        self.assertEqual(payload["unseen"], _UNSEEN)
        self.assertGreaterEqual(payload["non_rust_suffixes"][".py"], 1)
        self.assertNotIn(".rs", payload["non_rust_suffixes"])

    def test_a_requirements_file_is_unclassified_and_markdown_is_only_counted(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _tree(root)
            (root / "engine").mkdir(parents=True)
            (root / "engine" / "requirements.txt").write_text("pyyaml\n")
            (root / "core" / "pyproject.toml").write_text("[project]\nname='enedi'\n")
            (root / "engine" / "Pipfile").write_text("[packages]\n")
            (root / "studio" / "web" / "app.js").parent.mkdir(parents=True)
            (root / "studio" / "web" / "app.js").write_text("console.log(1)\n")
            payload = inventory(root, "abc123")
        self.assertEqual(
            payload["findings"],
            [
                "unclassified executable path: core/pyproject.toml",
                "unclassified executable path: engine/Pipfile",
                "unclassified executable path: engine/requirements.txt",
            ],
        )
        self.assertEqual(payload["non_rust_suffixes"][".md"], 1)
        self.assertEqual(payload["non_rust_suffixes"][".js"], 1)
        self.assertEqual(payload["allowed_interoperation"], [])

    def test_build_output_is_not_source(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _tree(root)
            generated = root / "target" / "release" / "engine.py"
            generated.parent.mkdir(parents=True)
            generated.write_text("print(1)\n")
            bundled = root / "dist" / "Enedi.app" / "Contents" / "engine.py"
            bundled.parent.mkdir(parents=True)
            bundled.write_text("print(1)\n")
            payload = inventory(root, "abc123")
        self.assertEqual(payload["findings"], [])
        self.assertNotIn(".py", payload["non_rust_suffixes"])

    def test_a_missing_tree_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing = Path(tmp) / "absent"
            payload = inventory(missing, "abc123")
        self.assertEqual(payload["findings"], [f"no source tree at {missing}"])
        self.assertEqual(payload["allowed_interoperation"], [])
        self.assertEqual(payload["non_rust_suffixes"], {})
        self.assertEqual(payload["unseen"], _UNSEEN)

    def test_the_command_stays_unsigned_when_no_executable_path_is_present(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _tree(root)
            out = io.StringIO()
            with redirect_stdout(out):
                code = main(["source_inventory", str(root)])
        payload = json.loads(out.getvalue())
        self.assertEqual(code, 1)
        self.assertEqual(payload["findings"], [])
        self.assertEqual(payload["allowed_interoperation"], [])
        self.assertEqual(payload["unseen"], _UNSEEN)
        text = out.getvalue().lower()
        self.assertNotIn("complete", text)
        self.assertNotIn("shippable", text)
        self.assertNotIn("signed off", text)


if __name__ == "__main__":
    unittest.main()
