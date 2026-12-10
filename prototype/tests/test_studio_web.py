"""The table serves Studio's browser build in place of the classic web faces."""

from __future__ import annotations

import gzip
import http.cookiejar
import os
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from pathlib import Path
from unittest.mock import patch

from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app, make_server

SCENARIOS = os.path.join(os.path.dirname(__file__), "..", "scenarios")
TOKEN = "test-token"
INDEX = "<!doctype html><title>Enedi</title><script type=module src=./app.js></script>"


class TestStudioWeb(unittest.TestCase):
    def setUp(self) -> None:
        self.build = tempfile.TemporaryDirectory()
        root = Path(self.build.name)
        (root / "index.html").write_text(INDEX)
        (root / "app.js").write_text("export default async function init() {}")
        (root / "app_bg.wasm").write_bytes(b"\0asm\1\0\0\0")
        (root / "Inter-Regular.ttf").write_bytes(b"font")
        (root / "snippets" / "rune-x" / "src").mkdir(parents=True)
        (root / "snippets" / "rune-x" / "src" / "glue.js").write_text("export {}")
        self.env = patch.dict(os.environ, {"DM_STUDIO_WEB": str(root)})
        self.env.start()
        self.app = build_app(
            os.path.join(SCENARIOS, "the_haunting.yaml"), db=":memory:", campaign_id="web",
            provider=ScriptedProvider(["."]), seed=1, token=TOKEN)
        self.httpd = make_server(self.app, "127.0.0.1", 0)
        self.base = f"http://127.0.0.1:{self.httpd.server_address[1]}"
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))

    def tearDown(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()
        self.env.stop()
        self.build.cleanup()

    def get(self, path: str) -> tuple[int, str, bytes]:
        try:
            with self.opener.open(self.base + path) as reply:
                return reply.status, reply.headers.get("Content-Type", ""), reply.read()
        except urllib.error.HTTPError as err:
            return err.code, err.headers.get("Content-Type", ""), err.read()

    def test_player_and_gm_faces_are_studio_behind_the_token(self) -> None:
        self.assertEqual(self.get("/play")[0], 403)
        for path in ("/", "/play", "/join", "/gm"):
            code, mime, body = self.get(f"{path}?k={TOKEN}")
            self.assertEqual(code, 200, path)
            self.assertIn("text/html", mime)
            self.assertEqual(body.decode(), INDEX)
        names = {cookie.name for cookie in self.jar}
        self.assertIn("dm_token", names)
        self.assertIn("dm_gm", names)

    def test_code_and_fonts_load_without_the_token(self) -> None:
        self.assertEqual(self.get("/app.js")[:2], (200, "text/javascript; charset=utf-8"))
        code, mime, body = self.get("/app_bg.wasm")
        self.assertEqual((code, mime, body[:4]), (200, "application/wasm", b"\0asm"))
        self.assertEqual(self.get("/Inter-Regular.ttf")[:2], (200, "font/ttf"))
        self.assertEqual(self.get("/snippets/rune-x/src/glue.js")[0], 200)
        self.assertEqual(self.get("/snippets/../../index.html")[0], 404)
        self.assertEqual(self.get("/snippets/missing.js")[0], 404)

    def test_the_wasm_is_gzipped_and_revalidated_by_etag(self) -> None:
        request = urllib.request.Request(self.base + "/app_bg.wasm", headers={"Accept-Encoding": "gzip"})
        with self.opener.open(request) as reply:
            self.assertEqual(reply.headers["Content-Encoding"], "gzip")
            self.assertEqual(reply.headers["Cache-Control"], "no-cache")
            self.assertEqual(gzip.decompress(reply.read())[:4], b"\0asm")
            etag = reply.headers["ETag"]
        again = urllib.request.Request(self.base + "/app_bg.wasm", headers={"If-None-Match": etag})
        with self.assertRaises(urllib.error.HTTPError) as unchanged:
            self.opener.open(again)
        self.assertEqual(unchanged.exception.code, 304)

    def test_the_classic_faces_stay_reachable(self) -> None:
        code, _, body = self.get(f"/classic?k={TOKEN}")
        self.assertEqual(code, 200)
        self.assertNotEqual(body.decode(), INDEX)
        self.assertEqual(self.get(f"/classic/gm?k={TOKEN}")[0], 200)


if __name__ == "__main__":
    unittest.main()
