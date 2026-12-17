"""A release artefact must not require a bundled interpreter or a Python fallback.

This locks the local read of an existing artefact. It does not build, sign,
or notarize, and it does not close M8.
"""

import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

from tools.quality.release_runtime import check, main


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


if __name__ == "__main__":
    unittest.main()
