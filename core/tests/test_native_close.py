"""Native handles must drop SQLite before a temporary campaign file is removed."""
import tempfile
import unittest
from pathlib import Path

import enedi_core


class NativeCloseTests(unittest.TestCase):
    def test_close_releases_the_campaign_file(self):
        """Windows refuses to delete a SQLite file while the native handle is open."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        path = str(Path(folder.name) / "campaign.sqlite")

        store = enedi_core.NativeStore(path)
        store.execute("SELECT 1", "[]")
        store.close()
        store.close()
        with self.assertRaises(Exception) as caught:
            store.execute("SELECT 1", "[]")
        self.assertIn("closed", str(caught.exception).lower())

        archive = enedi_core.NativeArchive(path)
        archive.counts()
        archive.close()
        with self.assertRaises(Exception) as archive_caught:
            archive.counts()
        self.assertIn("closed", str(archive_caught.exception).lower())

        mirror_path = str(Path(folder.name) / "campaign.graph.sqlite")
        mirror = enedi_core.NativeGraphMirror(mirror_path)
        mirror.evidence("camp", "pc")
        mirror.close()
        with self.assertRaises(Exception) as mirror_caught:
            mirror.evidence("camp", "pc")
        self.assertIn("closed", str(mirror_caught.exception).lower())

        Path(path).unlink()
        Path(mirror_path).unlink()
        self.assertFalse(Path(path).exists())
        self.assertFalse(Path(mirror_path).exists())


if __name__ == "__main__":
    unittest.main()
