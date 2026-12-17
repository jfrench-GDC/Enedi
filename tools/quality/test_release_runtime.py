"""A release artefact must not require a bundled interpreter, script, bridge, or hidden fallback.

This locks the local read of an existing artefact. It does not build, launch,
sign, or notarize, and it does not close M8.
"""

import io
import json
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

from tools.quality.release_runtime import check, inventory, main


def _app(root: Path, name: str = "Enedi.app") -> Path:
    app = root / name
    (app / "Contents" / "Resources").mkdir(parents=True)
    (app / "Contents" / "MacOS").mkdir()
    return app


class ReleaseRuntimeListing(unittest.TestCase):
    def test_a_bundled_interpreter_binary_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            binary = app / "Contents" / "Resources" / "python" / "bin" / "python3"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"")
            found = check(app)
        self.assertEqual(
            found,
            ["bundled interpreter is required: Contents/Resources/python/bin/python3"],
        )

    def test_a_listing_that_requires_a_python_fallback_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            listing = app / "Contents" / "Resources" / "runtime.json"
            listing.write_text(json.dumps({"python_fallback": "required"}))
            found = check(app)
        self.assertEqual(found, ["python fallback is required: runtime.json"])

    def test_a_listing_that_requires_a_bundled_interpreter_fails_without_a_binary(self):
        with tempfile.TemporaryDirectory() as tmp:
            listing = Path(tmp) / "runtime.json"
            listing.write_text(
                json.dumps(
                    {"runtimes": [{"role": "bundled interpreter", "required": True}]}
                )
            )
            found = check(listing)
        self.assertEqual(found, ["bundled interpreter is required: runtime.json"])

    def test_an_optional_runtime_listing_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            (app / "Contents" / "Resources" / "runtime.txt").write_text(
                "bundled interpreter: optional\npython fallback: false\n"
            )
            (app / "Contents" / "Info.plist").write_text(
                """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Enedi</string>
  <key>python_fallback</key><string>optional</string>
</dict></plist>
"""
            )
            found = check(app)
        self.assertEqual(found, [])

    def test_a_text_listing_can_require_both(self):
        with tempfile.TemporaryDirectory() as tmp:
            listing = Path(tmp) / "runtime.txt"
            listing.write_text(
                "# local note\nbundled interpreter: required\npython fallback: required\n"
            )
            found = check(listing)
        self.assertEqual(
            found,
            [
                "bundled interpreter is required: runtime.txt",
                "python fallback is required: runtime.txt",
            ],
        )

    def test_a_missing_artefact_is_not_a_pass(self):
        missing = Path(tempfile.gettempdir()) / "enedi-missing-release-artefact"
        found = check(missing)
        self.assertEqual(found, [f"no release artefact at {missing}"])

    def test_a_disk_image_is_not_mounted(self):
        with tempfile.TemporaryDirectory() as tmp:
            image = Path(tmp) / "Enedi-0.1.0.dmg"
            image.write_bytes(b"not a real disk image")
            found = check(image)
            folder = check(Path(tmp))
            untouched = image.read_bytes()
        self.assertEqual(found, ["this check does not mount or notarize a disk image"])
        self.assertEqual(folder, ["this check does not mount or notarize a disk image"])
        self.assertEqual(untouched, b"not a real disk image")

    def test_a_script_outside_the_bundled_python_tree_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            script = app / "Contents" / "Resources" / "engine" / "dmcore" / "engine.py"
            script.parent.mkdir(parents=True)
            script.write_text("print('play')\n")
            found = check(app)
        self.assertEqual(
            found,
            ["script is required: Contents/Resources/engine/dmcore/engine.py"],
        )

    def test_a_shell_script_that_invokes_python_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            script = app / "Contents" / "Resources" / "engine" / "start.sh"
            script.parent.mkdir(parents=True)
            script.write_text("#!/usr/bin/env python3\n")
            found = check(app)
        self.assertEqual(found, ["script is required: Contents/Resources/engine/start.sh"])

    def test_a_versioned_interpreter_binary_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            binary = app / "Contents" / "Resources" / "python" / "bin" / "python3.13"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"")
            found = check(app)
        self.assertEqual(
            found,
            ["bundled interpreter is required: Contents/Resources/python/bin/python3.13"],
        )

    def test_a_python_tree_without_the_named_binary_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            module = app / "Contents" / "Resources" / "python" / "lib" / "encodings" / "utf_8.py"
            module.parent.mkdir(parents=True)
            module.write_text("pass\n")
            found = check(app)
        self.assertEqual(found, ["bundled interpreter is required: Contents/Resources/python"])

    def test_a_pyo3_bridge_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            binary = app / "Contents" / "Resources" / "python" / "bin" / "python3"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"")
            bridge = (
                app
                / "Contents"
                / "Resources"
                / "python"
                / "lib"
                / "python3.13"
                / "site-packages"
                / "enedi_core.abi3.so"
            )
            bridge.parent.mkdir(parents=True)
            bridge.write_bytes(b"")
            found = check(app)
        self.assertEqual(
            found,
            [
                "bundled interpreter is required: Contents/Resources/python/bin/python3",
                "bridge is required: Contents/Resources/python/lib/python3.13/site-packages/enedi_core.abi3.so",
            ],
        )

    def test_a_launch_file_that_names_a_machine_python_is_a_hidden_fallback(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            launch = app / "Contents" / "MacOS" / "Enedi"
            body = b"prefix /opt/homebrew/bin/python3 middle /usr/local/bin/python3 suffix"
            launch.write_bytes(body)
            found = check(app)
            untouched = launch.read_bytes()
        self.assertEqual(
            found,
            [
                "hidden fallback is required: Contents/MacOS/Enedi: /opt/homebrew/bin/python3",
                "hidden fallback is required: Contents/MacOS/Enedi: /usr/local/bin/python3",
            ],
        )
        self.assertEqual(untouched, body)

    def test_a_bundled_node_runtime_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            binary = app / "Contents" / "Resources" / "node" / "bin" / "node"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"")
            found = check(app)
        self.assertEqual(found, ["node runtime is required: Contents/Resources/node/bin/node"])

    def test_a_python_requirements_file_is_a_package_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            manifest = app / "Contents" / "Resources" / "engine" / "requirements.txt"
            manifest.parent.mkdir(parents=True)
            manifest.write_text("pyyaml\n")
            found = check(app)
        self.assertEqual(
            found,
            ["package manifest is required: Contents/Resources/engine/requirements.txt"],
        )

    def test_a_node_package_manifest_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            manifest = app / "Contents" / "Resources" / "engine" / "package.json"
            manifest.parent.mkdir(parents=True)
            manifest.write_text("{}\n")
            cargo = app / "Contents" / "Resources" / "engine" / "Cargo.toml"
            cargo.write_text('[package]\nname = "enedi"\n')
            found = check(app)
        self.assertEqual(
            found,
            ["package manifest is required: Contents/Resources/engine/package.json"],
        )

    def test_a_listing_can_require_a_script_a_bridge_a_hidden_fallback_or_node(self):
        with tempfile.TemporaryDirectory() as tmp:
            listing = Path(tmp) / "runtime.json"
            listing.write_text(
                json.dumps(
                    {
                        "script": "required",
                        "bridge": "required",
                        "hidden_fallback": "required",
                        "node_runtime": "required",
                        "package_manifest": "required",
                    }
                )
            )
            found = check(listing)
        self.assertEqual(
            found,
            [
                "script is required: runtime.json",
                "bridge is required: runtime.json",
                "hidden fallback is required: runtime.json",
                "node runtime is required: runtime.json",
                "package manifest is required: runtime.json",
            ],
        )

    def test_an_optional_script_bridge_or_node_runtime_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            listing = Path(tmp) / "runtime.json"
            listing.write_text(
                json.dumps(
                    {
                        "script": "optional",
                        "bridge": False,
                        "hidden_fallback": "false",
                        "node_runtime": "no",
                        "package_manifest": "optional",
                    }
                )
            )
            found = check(listing)
        self.assertEqual(found, [])

    def test_the_command_fails_for_a_required_fallback_and_passes_when_neither_is_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            required = root / "required.json"
            required.write_text(json.dumps({"python_fallback": "required"}))
            clean = _app(root, "Clean.app")
            failed = io.StringIO()
            with redirect_stdout(failed):
                failure = main(["release_runtime", str(required)])
            passed = io.StringIO()
            with redirect_stdout(passed):
                success = main(["release_runtime", str(clean)])
        self.assertEqual(failure, 1)
        self.assertIn("python fallback is required", failed.getvalue())
        self.assertEqual(success, 0)
        self.assertIn("does not list a bundled interpreter", passed.getvalue())
        self.assertNotIn("complete", passed.getvalue().lower())


_UNSEEN = [
    "this check does not launch the process",
    "this check does not mount or notarize a disk image",
    "this check does not read a Windows or Linux package",
    "this check does not build on a clean machine with no Python or Node installed",
    "this check does not read a package manifest outside the release artefact",
    "this check does not classify executable paths in the source tree",
    "an empty result leaves the distribution unsigned",
]


class ReleaseRuntimeInventory(unittest.TestCase):
    def test_a_clean_artefact_still_leaves_the_unread_gaps(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            payload = inventory(app, "abc123")
        self.assertEqual(payload["commit"], "abc123")
        self.assertEqual(payload["findings"], [])
        self.assertEqual(payload["unseen"], _UNSEEN)
        text = json.dumps(payload).lower()
        self.assertNotIn("complete", text)
        self.assertNotIn("shippable", text)
        self.assertNotIn("signed off", text)

    def test_a_missing_runtime_file_is_refused_by_the_inventory(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing = Path(tmp) / "runtime.json"
            payload = inventory(missing, "abc123")
        self.assertEqual(payload["findings"], [f"no release artefact at {missing}"])
        self.assertEqual(payload["unseen"], _UNSEEN)

    def test_an_inventory_refuses_a_disk_image_unread(self):
        with tempfile.TemporaryDirectory() as tmp:
            image = Path(tmp) / "Enedi-0.1.0.dmg"
            image.write_bytes(b"not a real disk image")
            payload = inventory(image, "abc123")
            untouched = image.read_bytes()
        self.assertEqual(
            payload["findings"],
            ["this check does not mount or notarize a disk image"],
        )
        self.assertIn("this check does not mount or notarize a disk image", payload["unseen"])
        self.assertEqual(untouched, b"not a real disk image")

    def test_the_inventory_command_records_this_commit_and_stays_unsigned(self):
        root = Path(__file__).resolve().parents[2]
        expected = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=root, text=True
        ).strip()
        with tempfile.TemporaryDirectory() as tmp:
            app = _app(Path(tmp))
            out = io.StringIO()
            with redirect_stdout(out):
                code = main(["release_runtime", "--inventory", str(app)])
        payload = json.loads(out.getvalue())
        self.assertEqual(code, 1)
        self.assertEqual(payload["commit"], expected)
        self.assertEqual(payload["findings"], [])
        self.assertEqual(payload["unseen"], _UNSEEN)
        self.assertNotIn("complete", out.getvalue().lower())
        self.assertNotIn("shippable", out.getvalue().lower())


if __name__ == "__main__":
    unittest.main()
