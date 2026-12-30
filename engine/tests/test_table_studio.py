"""The table host serves Studio's browser build, and keeps the host's own files."""

import gzip
import json
import tempfile
import unittest
from pathlib import Path

from tests.native_table import GUEST_TOKEN, HOST_TOKEN, Desk, written_table

QUAY = ("id: quay\ntitle: Quay\nruleset: ember-lite\nstarting_location: quay\n"
        "locations:\n- {id: quay, name: Quay, exits: []}\n")
OVERLAY = json.dumps({"id": "tide", "name": "Tide"})
PNG = b"\x89PNG\r\n\x1a\nrest"


class StudioPages(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.table = written_table(self.folder)
        self.addCleanup(self.table.stop)
        self.shelf = self.folder / "content"
        web = self.folder / "web"
        (web / "app.js").write_text("export default async function init() {}", encoding="utf-8")
        (web / "Inter-Regular.ttf").write_bytes(b"font")
        (web / "snippets" / "x" / "src").mkdir(parents=True)
        (web / "snippets" / "x" / "src" / "glue.js").write_text("export {}", encoding="utf-8")

    def test_every_page_is_studio_and_needs_the_token(self):
        for path in ("/", "/play", "/join", "/gm"):
            self.assertEqual(Desk(self.table.port, "wrong").raw("GET", path)[0], 403)
            status, kind, body = Desk(self.table.port, HOST_TOKEN).raw("GET", path)
            self.assertEqual((status, kind.split(";")[0], body), (200, "text/html", b"<title>desk</title>"))

    def test_code_and_fonts_load_without_a_token(self):
        reader = Desk(self.table.port, "wrong")
        for path, kind in (("/app.js", "text/javascript"), ("/app_bg.wasm", "application/wasm"),
                           ("/Inter-Regular.ttf", "font/ttf"), ("/snippets/x/src/glue.js", "text/javascript")):
            status, said, body = reader.raw("GET", path)
            self.assertEqual((status, said.split(";")[0]), (200, kind), path)
            self.assertTrue(body)
        for path in ("/snippets/../../index.html", "/snippets/..%2F..%2Findex.html", "/snippets/missing.js"):
            self.assertNotIn(b"<title>desk</title>", reader.raw("GET", path)[2], path)

    def test_the_code_is_sent_small_and_only_once(self):
        reader = Desk(self.table.port, "wrong")
        _, _, body = reader.raw("GET", "/app_bg.wasm", Accept_Encoding="gzip")
        self.assertEqual(reader.headers["Content-Encoding"], "gzip")
        self.assertEqual(gzip.decompress(body), b"\0asm")
        self.assertEqual(reader.headers["Cache-Control"], "no-cache")
        tag = reader.headers["ETag"]
        self.assertEqual(reader.raw("GET", "/app_bg.wasm", If_None_Match=tag)[::2], (304, b""))

    def test_studio_reads_the_scenarios_and_pictures_beside_the_table(self):
        (self.shelf / "scenarios" / "room.art").mkdir()
        (self.shelf / "scenarios" / "room.art" / "door.png").write_bytes(PNG)
        self.assertEqual(Desk(self.table.port, "wrong").raw("GET", "/api/studio/scenarios")[0], 403)
        gm = self.table.gm()
        files = {row["file"]: row["text"] for row in gm.get("/api/studio/scenarios")[1]["files"]}
        self.assertIn("title: Three seats", files["room.yaml"])
        self.assertEqual(gm.get("/api/studio/scenario?file=room.yaml")[1]["file"], "room.yaml")
        self.assertEqual(gm.raw("GET", "/api/studio/scenario?file=../web/index.html")[0], 400)
        self.assertIn("room.art/door.png", gm.get("/api/studio/assets")[1]["files"])
        self.assertEqual(gm.raw("GET", "/api/studio/asset?path=room.art/door.png"), (200, "image/png", PNG))
        self.assertEqual(gm.raw("GET", "/api/studio/asset?path=room.art/door.png", Range="bytes=1-3")[::2], (206, b"PNG"))
        for bad in ("room.art/../room.yaml", "room.yaml", "../web/index.html", ""):
            self.assertEqual(gm.raw("GET", f"/api/studio/asset?path={bad}")[0], 404, bad)

    def test_only_the_gm_page_changes_the_hosts_files(self):
        gm, scenarios = self.table.gm(), self.shelf / "scenarios"
        status, quay = gm.post("/api/studio/scenario", {"file": "quay.yaml", "text": QUAY})
        self.assertEqual(status, 200, quay)
        kept = sorted(path.name for path in scenarios.iterdir())
        for other in (self.table.player(), self.table.player("alpha")):
            for route in ("scenario", "scenario-remove", "scenario-copy", "scenario-import", "rules",
                          "rules-reset", "asset-copy", "asset-remove"):
                body = {"id": "tide", "text": OVERLAY, "file": "quay.yaml", "revision": quay["revision"]}
                self.assertEqual(other.post(f"/api/studio/{route}", body)[0], 403, route)
            self.assertEqual(other.raw("POST", "/api/studio/asset?path=quay.art/pier.png", PNG)[0], 403)
        self.assertEqual(sorted(path.name for path in scenarios.iterdir()), kept)

        # A page that never read a file, or read an older one, cannot replace it.
        edit = {"file": "quay.yaml", "text": QUAY.replace("Quay", "Pier"), "revision": quay["revision"]}
        self.assertEqual(gm.post("/api/studio/scenario", edit)[0], 200)
        for stale in (edit, {"file": "quay.yaml", "text": QUAY}, {"file": "odd.yaml", "text": "id: odd\nwether: fog\n"}):
            self.assertEqual(gm.post("/api/studio/scenario", stale)[0], 400)
        self.assertIn("title: Pier", (scenarios / "quay.yaml").read_text(encoding="utf-8"))
        self.assertFalse((scenarios / "odd.yaml").exists())
        self.assertEqual(gm.post("/api/studio/scenario-copy", {"file": "quay.yaml", "id": "pier"})[1]["id"], "pier")

        status, saved = gm.post("/api/studio/rules", {"id": "tide", "text": OVERLAY})
        self.assertEqual(status, 200, saved)
        self.assertEqual(gm.get("/api/studio/rules")[1]["overlays"], {"tide": OVERLAY})
        self.assertEqual(gm.post("/api/studio/rules", {"id": "tide", "text": "{}"})[0], 400)
        self.assertEqual(gm.post("/api/studio/rules-reset", {"id": "tide", "revision": saved["revision"]})[0], 200)

        self.assertEqual(gm.raw("POST", "/api/studio/asset?path=quay.art/pier.png", PNG)[0], 200)
        self.assertEqual(gm.raw("POST", "/api/studio/asset?path=../pier.png", PNG)[0], 400)
        self.assertEqual(gm.post("/api/studio/asset-copy", {"from": "quay.art/pier.png", "to": "quay.icons/pier.png"})[0], 200)
        self.assertEqual(gm.post("/api/studio/asset-remove", {"path": "quay.art/pier.png"})[0], 200)
        self.assertEqual(list(gm.get("/api/studio/assets")[1]["files"]), ["quay.icons/pier.png"])
        now = gm.get("/api/studio/scenario?file=quay.yaml")[1]["revision"]
        self.assertEqual(gm.post("/api/studio/scenario-remove", {"file": "quay.yaml", "revision": now})[0], 200)
        self.assertFalse((scenarios / "quay.yaml").exists())

    def test_the_relay_carries_only_calls_to_enedis_own_services(self):
        for desk in (self.table.player(), self.table.gm()):
            for url in ("https://example.com/", "file:///etc/passwd", "http://127.0.0.1/", ""):
                self.assertIn(desk.post("/api/platform", {"method": "GET", "url": url})[0], (400, 403), url)
        self.assertEqual(Desk(self.table.port, "wrong").raw("POST", "/api/platform", b"{}")[0], 403)

    def test_the_live_stream_needs_the_token_and_never_tells_it(self):
        self.assertEqual(Desk(self.table.port, "wrong").raw("GET", "/api/stream")[0], 403)
        status, kind, body = self.table.player("alpha").raw("GET", "/api/stream")
        self.assertEqual((status, kind), (200, "text/event-stream"))
        self.assertIn(b"state_revision", body)
        for token in (HOST_TOKEN, GUEST_TOKEN):
            self.assertNotIn(token.encode(), body)


if __name__ == "__main__":
    unittest.main()
