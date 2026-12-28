"""The table serves Studio's browser build in place of the classic web faces."""

from __future__ import annotations

import base64
import email.message
import gzip
import hashlib
import hmac
import http.cookiejar
import io
import json
import os
import socket
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path
from unittest.mock import patch

from dmcore import studio_web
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


    def post(self, path: str, body: dict) -> tuple[int, dict]:
        request = urllib.request.Request(
            self.base + path, data=json.dumps(body).encode(), method="POST",
            headers={"Content-Type": "application/json"})
        try:
            with self.opener.open(request) as reply:
                return reply.status, json.loads(reply.read())
        except urllib.error.HTTPError as err:
            return err.code, json.loads(err.read())

    def test_studio_reads_the_hosts_scenarios_and_pictures(self) -> None:
        self.assertEqual(self.get("/api/studio/scenarios")[0], 403)
        self.get(f"/play?k={TOKEN}")
        code, _, body = self.get("/api/studio/scenarios")
        self.assertEqual(code, 200)
        files = {row["file"]: row["text"] for row in json.loads(body)["files"]}
        self.assertIn("id: the-haunting", files["the_haunting.yaml"])
        code, _, body = self.get("/api/studio/scenario?file=the_haunting.yaml")
        self.assertEqual((code, json.loads(body)["file"]), (200, "the_haunting.yaml"))
        self.assertEqual(self.get("/api/studio/scenario?file=../dmcore/serve.py")[0], 400)

        files = json.loads(self.get("/api/studio/assets")[2])["files"]
        self.assertIn("library.art/join-table.png", files)
        code, mime, body = self.get("/api/studio/asset?path=library.art/join-table.png")
        self.assertEqual((code, mime, body[:4]), (200, "image/png", b"\x89PNG"))
        art = [*Path(SCENARIOS, "library.art").glob("*.jpg")][0].name
        self.assertEqual(self.get(f"/api/studio/asset?path=library.art/{art}")[1], "image/jpeg")
        for bad in ("library.art/../the_haunting.yaml", "the_haunting.yaml",
                    "../dmcore/serve.py", ""):
            self.assertEqual(self.get(f"/api/studio/asset?path={bad}")[0], 404, bad)
        part = urllib.request.Request(
            self.base + "/api/studio/asset?path=library.art/join-table.png",
            headers={"Range": "bytes=1-3"})
        with self.opener.open(part) as reply:
            self.assertEqual((reply.status, reply.read()), (206, b"PNG"))

    def test_the_library_is_saved_by_the_same_rust_writer_as_the_native_host(self) -> None:
        text = ("id: quay\ntitle: Quay\nruleset: ember-lite\nstarting_location: quay\n"
                "locations:\n- {id: quay, name: Quay, exits: []}\n")
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            with patch.object(studio_web.paths, "scenarios_dir", lambda: root):
                made = studio_web.write_scenario({"file": "quay.yaml", "text": text})
                opened = studio_web.scenario_file("quay.yaml")
                self.assertEqual(opened["revision"], made["revision"])
                edit = {"file": "quay.yaml", "text": text.replace("Quay", "Pier"),
                        "revision": made["revision"]}
                studio_web.write_scenario(edit)
                for refused in (edit, {"file": "quay.yaml", "text": text},
                                {"file": "odd.yaml", "text": "id: odd\nwether: fog\n"}):
                    with self.assertRaises(studio_web.Refused):
                        studio_web.write_scenario(refused)
                copied = studio_web.copy_scenario({"file": "quay.yaml", "id": "pier"})
                self.assertEqual(copied["id"], "pier")
                self.assertEqual(sorted(path.name for path in root.iterdir()),
                                 ["pier.yaml", "quay.yaml"])

    def test_play_cannot_launch_a_shared_party_table_but_gm_can(self) -> None:
        """Shared-token multi-seat: /play clears dm_gm, so /api/launch needs /gm."""
        self.get(f"/play?k={TOKEN}")
        code, body = self.post("/api/launch", {"file": "nightmare_dicebound.yaml", "fresh": False})
        self.assertEqual(code, 403, body)
        self.assertIn("/gm", body.get("error", ""))
        self.get(f"/gm?k={TOKEN}")
        code, body = self.post("/api/launch", {"file": "nightmare_dicebound.yaml", "fresh": False})
        self.assertEqual(code, 200, body)
        self.assertEqual(body.get("running_file"), "nightmare_dicebound.yaml")
        code, body = self.post("/api/launch", {"file": "the_haunting.yaml", "fresh": False})
        self.assertEqual(code, 200, body)
        self.assertEqual(body.get("running_file"), "the_haunting.yaml")

    def test_a_page_changes_the_hosts_files_only_from_the_gm_page(self) -> None:
        text = ("id: quay\ntitle: Quay\nruleset: ember-lite\nstarting_location: quay\n"
                "locations:\n- {id: quay, name: Quay, exits: []}\n")
        overlay = json.dumps({"id": "tide", "name": "Tide"})
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            with (patch.object(studio_web.paths, "scenarios_dir", lambda: root),
                  patch.object(studio_web.paths, "rulesets_dir", lambda: root / "rules")):
                quay = studio_web.write_scenario({"file": "quay.yaml", "text": text})
                self.assertEqual(self.post("/api/studio/rules", {"id": "tide", "text": overlay})[0], 403)
                # The Haunting seats four; the shared link changes no host files.
                self.get(f"/play?k={TOKEN}")
                for route in studio_web.WRITES:
                    self.assertEqual(self.post(f"/api/studio/{route}", {
                        "id": "tide", "text": overlay, "file": "quay.yaml",
                        "revision": quay["revision"]})[0], 403, route)
                self.assertEqual(self.upload("quay.art/pier.png", b"png")[0], 403)
                self.assertEqual([path.name for path in root.iterdir()], ["quay.yaml"])

                self.get(f"/gm?k={TOKEN}")
                code, saved = self.post("/api/studio/rules", {"id": "tide", "text": overlay})
                self.assertEqual(code, 200, saved)
                shelf = json.loads(self.get("/api/studio/rules")[2])
                self.assertEqual(shelf, {"overlays": {"tide": overlay}})
                # A page that never read the file cannot replace it.
                self.assertEqual(self.post("/api/studio/rules", {"id": "tide", "text": "{}"})[0], 400)
                self.assertEqual(self.post("/api/studio/rules-reset", {
                    "id": "tide", "revision": saved["revision"]})[0], 200)

                self.assertEqual(self.upload("quay.art/pier.png", b"png")[0], 200)
                self.assertEqual(self.upload("../pier.png", b"png")[0], 400)
                self.assertEqual(self.post("/api/studio/asset-copy", {
                    "from": "quay.art/pier.png", "to": "quay.icons/pier.png"})[0], 200)
                self.assertEqual(self.post("/api/studio/asset-remove", {
                    "path": "quay.art/pier.png"})[0], 200)
                self.assertEqual(sorted(json.loads(self.get("/api/studio/assets")[2])["files"]),
                                 ["quay.icons/pier.png"])
                self.assertEqual(self.post("/api/studio/scenario-remove", {
                    "file": "quay.yaml", "revision": quay["revision"]})[0], 200)
                self.assertFalse((root / "quay.yaml").exists())
                self.assertEqual(self.post("/api/studio/catalog", {"action": "--save"})[0], 404)

    def upload(self, path: str, data: bytes) -> tuple[int, dict]:
        request = urllib.request.Request(
            f"{self.base}/api/studio/asset?path={path}", data=data, method="POST",
            headers={"Content-Type": "image/png"})
        try:
            with self.opener.open(request) as reply:
                return reply.status, json.loads(reply.read())
        except urllib.error.HTTPError as err:
            return err.code, json.loads(err.read())

    def test_platform_relay_reaches_only_the_platform(self) -> None:
        auth = studio_web.platform_bases()[0]
        self.assertTrue(studio_web.relay_allowed(f"{auth}/get-session"))
        self.assertTrue(studio_web.relay_allowed(studio_web.platform_bases()[2]))
        for url in ("https://example.com/", f"{auth}/../../other", f"{auth}/%2e%2e/x",
                    auth.replace("https://", "https://user@"), auth + "x/get-session",
                    "file:///etc/passwd", auth.replace("https://", "http://")):
            self.assertFalse(studio_web.relay_allowed(url), url)

        self.assertEqual(self.post("/api/platform", {"url": f"{auth}/get-session"})[0], 403)
        self.get(f"/play?k={TOKEN}")
        self.assertEqual(self.post("/api/platform", {"method": "GET", "url": "https://example.com/"})[0], 403)

        sent = []

        class Reply(io.BytesIO):
            status = 200

            def __init__(self) -> None:
                super().__init__(b'{"ok":true}')
                self.headers = email.message.Message()
                self.headers["Set-Cookie"] = "__Secure-neon-auth.session_token=abc; Path=/"
                self.headers["Set-Cookie"] = "other=1"
                self.headers["set-auth-jwt"] = "jwt"

        def open_(request, timeout=None):
            sent.append(request)
            return Reply()

        with patch.object(studio_web._OPENER, "open", open_):
            code, reply = self.post("/api/platform", {
                "method": "POST", "url": f"{auth}/sign-in/email",
                "headers": [["Origin", "http://localhost"], ["Host", "evil"], ["Cookie", "a=b"]],
                "body": base64.b64encode(b'{"email":"x"}').decode()})
        self.assertEqual(code, 200)
        self.assertEqual(reply["status"], 200)
        self.assertEqual(base64.b64decode(reply["body"]), b'{"ok":true}')
        cookies = [value for name, value in reply["headers"] if name.lower() == "set-cookie"]
        self.assertEqual(len(cookies), 2)
        request = sent[0]
        self.assertEqual((request.get_method(), request.data), ("POST", b'{"email":"x"}'))
        self.assertEqual(request.get_header("Origin"), "http://localhost")
        self.assertEqual(request.get_header("Cookie"), "a=b")
        self.assertIsNone(request.get_header("Host"))

    def test_shop_and_sync_relay_run_on_the_rust_owner(self) -> None:
        shop = studio_web.PLATFORM["DM_PLATFORM_SHOP"]
        self.get(f"/play?k={TOKEN}")
        with tempfile.TemporaryDirectory() as tmp:
            state = os.path.join(tmp, "platform-host.json")
            with patch.dict(os.environ, {
                "DM_PLATFORM_STATE": state,
                "DM_PLATFORM_LIVE": "0",
                "DM_PLATFORM_SIGNING_SECRET": "relay-test-secret",
            }):
                code, reply = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/submit/start",
                    "headers": [["Authorization", "Bearer not-a-session"]],
                    "body": base64.b64encode(b'{"kind":"scenario"}').decode(),
                })
        self.assertEqual(code, 200)
        self.assertEqual(reply["status"], 401)
        self.assertFalse(os.path.exists(state) and json.loads(Path(state).read_text()).get("submissions"))

    def test_relay_refuses_a_forged_trigger_and_an_unverified_shop_identity(self) -> None:
        shop = studio_web.PLATFORM["DM_PLATFORM_SHOP"]
        sync = studio_web.PLATFORM["DM_PLATFORM_SYNC"]
        self.get(f"/play?k={TOKEN}")
        secret = "relay-test-secret"
        with tempfile.TemporaryDirectory() as tmp:
            state = os.path.join(tmp, "platform-host.json")
            Path(state).write_text(json.dumps({
                "accounts": {
                    "admin-1": {
                        "name": "Admin", "email_verified": True, "banned": False, "admin": True,
                    }
                },
                "social_accounts": {
                    "bluesky": {"platform": "bluesky", "handle": "enedi.bsky.social", "enabled": True}
                },
                "posts": {},
            }), encoding="utf-8")
            env = {
                "DM_PLATFORM_STATE": state,
                "DM_PLATFORM_LIVE": "0",
                "DM_PLATFORM_SIGNING_SECRET": secret,
                "DM_PLATFORM_SCHEDULE_SECRET": "schedule-secret",
                "DM_PLATFORM_ISSUER": "https://auth.test",
            }
            with patch.dict(os.environ, env):
                code, forged = self.post("/api/platform", {
                    "method": "POST",
                    "url": sync,
                    "headers": [["x-neon-trigger-invocation-id", "tick-forged"]],
                    "body": base64.b64encode(b"{}").decode(),
                })
                self.assertEqual(code, 200)
                self.assertEqual(forged["status"], 401)
                saved = json.loads(Path(state).read_text())
                self.assertEqual(saved.get("posts") or {}, {})

                payload = base64.urlsafe_b64encode(json.dumps({
                    "sub": "forged-seller", "iss": "https://auth.test", "exp": int(time.time()) + 600,
                }).encode()).rstrip(b"=").decode()
                header = base64.urlsafe_b64encode(b'{"alg":"HS256","typ":"JWT"}').rstrip(b"=").decode()
                unsigned = f"{header}.{payload}.forged"
                code, refused = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/submit/start",
                    "headers": [["Authorization", f"Bearer {unsigned}"]],
                    "body": base64.b64encode(b'{"kind":"scenario"}').decode(),
                })
                self.assertEqual(code, 200)
                self.assertEqual(refused["status"], 401)
                saved = json.loads(Path(state).read_text())
                self.assertNotIn("forged-seller", saved.get("accounts") or {})

            with patch.dict(os.environ, {
                "DM_PLATFORM_STATE": state,
                "DM_PLATFORM_LIVE": "0",
            }, clear=False):
                os.environ.pop("DM_PLATFORM_SIGNING_SECRET", None)
                code, denied = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/submit/start",
                    "headers": [["Authorization", "Bearer not-a-session"]],
                    "body": base64.b64encode(b'{"kind":"scenario"}').decode(),
                })
                self.assertEqual(code, 403)
                self.assertIn("DM_PLATFORM_SIGNING_SECRET", denied.get("error", ""))

    def test_a_verified_session_does_not_mint_a_verified_shop_account(self) -> None:
        shop = studio_web.PLATFORM["DM_PLATFORM_SHOP"]
        self.get(f"/play?k={TOKEN}")
        secret = "relay-test-secret"
        with tempfile.TemporaryDirectory() as tmp:
            state = os.path.join(tmp, "platform-host.json")
            env = {
                "DM_PLATFORM_STATE": state,
                "DM_PLATFORM_LIVE": "0",
                "DM_PLATFORM_SIGNING_SECRET": secret,
                "DM_PLATFORM_ISSUER": "https://auth.test",
            }
            payload = base64.urlsafe_b64encode(json.dumps({
                "sub": "unverified-seller", "iss": "https://auth.test",
                "exp": int(time.time()) + 600,
            }).encode()).rstrip(b"=").decode()
            header = base64.urlsafe_b64encode(b'{"alg":"HS256","typ":"JWT"}').rstrip(b"=").decode()
            signing = f"{header}.{payload}"
            sig = base64.urlsafe_b64encode(
                hmac.new(secret.encode(), signing.encode(), hashlib.sha256).digest()
            ).rstrip(b"=").decode()
            token = f"{signing}.{sig}"
            with patch.dict(os.environ, env):
                code, reply = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/submit/start",
                    "headers": [["Authorization", f"Bearer {token}"]],
                    "body": base64.b64encode(b'{"kind":"scenario"}').decode(),
                })
            self.assertEqual(code, 200)
            self.assertEqual(reply["status"], 403)
            body = json.loads(base64.b64decode(reply["body"]))
            self.assertIn("Verify your email", body.get("error", ""))
            saved = json.loads(Path(state).read_text()) if os.path.exists(state) else {}
            account = (saved.get("accounts") or {}).get("unverified-seller") or {}
            self.assertIsNot(account.get("email_verified"), True)
            self.assertFalse(saved.get("submissions"))

    def test_relay_refreshes_a_seller_after_email_verification(self) -> None:
        shop = studio_web.PLATFORM["DM_PLATFORM_SHOP"]
        self.get(f"/play?k={TOKEN}")
        secret = "relay-test-secret"

        def token_for(verified: bool) -> str:
            claims = {
                "sub": "later-verified", "iss": "https://auth.test",
                "exp": int(time.time()) + 600,
            }
            if verified:
                claims["email_verified"] = True
            payload = base64.urlsafe_b64encode(json.dumps(claims).encode()).rstrip(b"=").decode()
            header = base64.urlsafe_b64encode(b'{"alg":"HS256","typ":"JWT"}').rstrip(b"=").decode()
            signing = f"{header}.{payload}"
            sig = base64.urlsafe_b64encode(
                hmac.new(secret.encode(), signing.encode(), hashlib.sha256).digest()
            ).rstrip(b"=").decode()
            return f"{signing}.{sig}"

        with tempfile.TemporaryDirectory() as tmp:
            state = os.path.join(tmp, "platform-host.json")
            env = {
                "DM_PLATFORM_STATE": state,
                "DM_PLATFORM_LIVE": "0",
                "DM_PLATFORM_SIGNING_SECRET": secret,
                "DM_PLATFORM_ISSUER": "https://auth.test",
            }
            with patch.dict(os.environ, env):
                code, listed = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/covers",
                    "headers": [["Authorization", f"Bearer {token_for(False)}"]],
                    "body": base64.b64encode(b'{"ids":[]}').decode(),
                })
                self.assertEqual(code, 200)
                self.assertEqual(listed["status"], 200)
                saved = json.loads(Path(state).read_text())
                self.assertIsNot(
                    saved["accounts"]["later-verified"].get("email_verified"), True)

                start = {
                    "kind": "scenario",
                    "item_id": "fog-chapel",
                    "title": "Fog chapel",
                    "package": {
                        "bytes": 12,
                        "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    },
                    "declarations": {
                        "owns_rights": True, "ai_use": "none",
                        "credits_sources": True, "accepts_terms": True,
                    },
                }
                code, started = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/submit/start",
                    "headers": [["Authorization", f"Bearer {token_for(True)}"]],
                    "body": base64.b64encode(json.dumps(start).encode()).decode(),
                })
            self.assertEqual(code, 200)
            self.assertEqual(started["status"], 200)
            body = json.loads(base64.b64decode(started["body"]))
            self.assertIn("upload_url", body)
            saved = json.loads(Path(state).read_text())
            self.assertIs(saved["accounts"]["later-verified"].get("email_verified"), True)

    def test_relay_refresh_keeps_stored_admin_and_ban_without_a_profile(self) -> None:
        shop = studio_web.PLATFORM["DM_PLATFORM_SHOP"]
        self.get(f"/play?k={TOKEN}")
        secret = "relay-test-secret"

        def token_for(sub: str) -> str:
            claims = {
                "sub": sub, "iss": "https://auth.test",
                "exp": int(time.time()) + 600, "email_verified": True,
            }
            payload = base64.urlsafe_b64encode(json.dumps(claims).encode()).rstrip(b"=").decode()
            header = base64.urlsafe_b64encode(b'{"alg":"HS256","typ":"JWT"}').rstrip(b"=").decode()
            signing = f"{header}.{payload}"
            sig = base64.urlsafe_b64encode(
                hmac.new(secret.encode(), signing.encode(), hashlib.sha256).digest()
            ).rstrip(b"=").decode()
            return f"{signing}.{sig}"

        start = {
            "kind": "scenario",
            "item_id": "fog-chapel",
            "title": "Fog chapel",
            "package": {
                "bytes": 12,
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            },
            "declarations": {
                "owns_rights": True, "ai_use": "none",
                "credits_sources": True, "accepts_terms": True,
            },
        }
        with tempfile.TemporaryDirectory() as tmp:
            state = os.path.join(tmp, "platform-host.json")
            Path(state).write_text(json.dumps({
                "accounts": {
                    "admin-1": {
                        "name": "Admin", "email_verified": True, "banned": False, "admin": True,
                    },
                    "banned-1": {
                        "name": "Banned", "email_verified": True, "banned": True, "admin": False,
                    },
                },
                "submissions": {
                    "sub-1": {
                        "id": "sub-1", "owner_id": "seller-1", "status": "pending",
                        "kind": "scenario", "item_id": "fog-chapel", "title": "Fog chapel",
                    }
                },
            }), encoding="utf-8")
            env = {
                "DM_PLATFORM_STATE": state,
                "DM_PLATFORM_LIVE": "0",
                "DM_PLATFORM_SIGNING_SECRET": secret,
                "DM_PLATFORM_ISSUER": "https://auth.test",
            }
            with patch.dict(os.environ, env):
                os.environ.pop("DATABASE_URL", None)
                code, listed = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/covers",
                    "headers": [["Authorization", f"Bearer {token_for('admin-1')}"]],
                    "body": base64.b64encode(b'{"ids":[]}').decode(),
                })
                self.assertEqual(code, 200)
                self.assertEqual(listed["status"], 200)
                saved = json.loads(Path(state).read_text())
                self.assertIs(saved["accounts"]["admin-1"].get("admin"), True)
                self.assertIsNot(saved["accounts"]["admin-1"].get("banned"), True)

                code, reviewed = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/admin/review",
                    "headers": [["Authorization", f"Bearer {token_for('admin-1')}"]],
                    "body": base64.b64encode(json.dumps({
                        "id": "sub-1", "action": "approve",
                    }).encode()).decode(),
                })
                self.assertEqual(code, 200)
                self.assertNotEqual(reviewed["status"], 403)
                reviewed_body = json.loads(base64.b64decode(reviewed["body"]))
                self.assertNotIn("Admins only", reviewed_body.get("error", ""))

                code, refused = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/submit/start",
                    "headers": [["Authorization", f"Bearer {token_for('banned-1')}"]],
                    "body": base64.b64encode(json.dumps(start).encode()).decode(),
                })
                self.assertEqual(code, 200)
                self.assertEqual(refused["status"], 403)
                refused_body = json.loads(base64.b64decode(refused["body"]))
                self.assertIn("banned", refused_body.get("error", "").lower())
                saved = json.loads(Path(state).read_text())
                self.assertIs(saved["accounts"]["banned-1"].get("banned"), True)

            Path(state).write_text(json.dumps({
                "accounts": {
                    "admin-1": {
                        "name": "Admin", "email_verified": True, "banned": False, "admin": True,
                    },
                },
            }), encoding="utf-8")
            with patch.dict(os.environ, {
                **env,
                "DATABASE_URL": "postgresql://ubuntu@/postgres?host=/var/run/postgresql-missing&sslmode=disable",
            }):
                code, listed = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/covers",
                    "headers": [["Authorization", f"Bearer {token_for('admin-1')}"]],
                    "body": base64.b64encode(b'{"ids":[]}').decode(),
                })
                self.assertEqual(code, 200)
                self.assertEqual(listed["status"], 200)
                saved = json.loads(Path(state).read_text())
                self.assertIs(saved["accounts"]["admin-1"].get("admin"), True)

    def test_relay_refuses_an_unsigned_shop_upload(self) -> None:
        shop = studio_web.PLATFORM["DM_PLATFORM_SHOP"]
        self.get(f"/play?k={TOKEN}")
        secret = "relay-test-secret"
        key = "submissions/seller-1/stolen/package.zip"
        original = base64.b64encode(b"original-package").decode()
        replaced = base64.b64encode(b"substituted-package").decode()
        with tempfile.TemporaryDirectory() as tmp:
            state = os.path.join(tmp, "platform-host.json")
            Path(state).write_text(json.dumps({"objects": {key: original}}), encoding="utf-8")
            env = {
                "DM_PLATFORM_STATE": state,
                "DM_PLATFORM_LIVE": "0",
                "DM_PLATFORM_SIGNING_SECRET": secret,
            }
            with patch.dict(os.environ, env):
                code, reply = self.post("/api/platform", {
                    "method": "POST",
                    "url": f"{shop}/upload",
                    "body": base64.b64encode(json.dumps({
                        "key": key, "bytes_b64": replaced,
                    }).encode()).decode(),
                })
                self.assertEqual(code, 403)
                saved = json.loads(Path(state).read_text())
                self.assertEqual(saved.get("objects", {}).get(key), original)
                expires = int(time.time()) + 600
                sig = hmac.new(
                    secret.encode(), f"GET:{key}:{expires}".encode(), hashlib.sha256
                ).hexdigest()
                got, _, body = self.get(
                    f"/api/object/{key}?expires={expires}&method=GET&sig={sig}")
                self.assertEqual(got, 200)
                self.assertEqual(body, b"original-package")
                self.assertIn("not relayed", reply.get("error", ""))

    def test_unsigned_object_put_is_refused_before_the_body_is_read(self) -> None:
        self.get(f"/play?k={TOKEN}")
        key = "submissions/seller-1/x/package.zip"
        original = base64.b64encode(b"original-package").decode()
        with tempfile.TemporaryDirectory() as tmp:
            state = os.path.join(tmp, "platform-host.json")
            Path(state).write_text(json.dumps({"objects": {key: original}}), encoding="utf-8")
            with patch.dict(os.environ, {
                "DM_PLATFORM_STATE": state,
                "DM_PLATFORM_LIVE": "0",
                "DM_PLATFORM_SIGNING_SECRET": "relay-test-secret",
            }):
                host, port = self.httpd.server_address[:2]
                sock = socket.create_connection((host, port), timeout=2)
                sock.sendall(
                    f"PUT /api/object/{key} HTTP/1.1\r\n"
                    f"Host: 127.0.0.1\r\n"
                    f"Content-Length: 5000000\r\n"
                    f"\r\n".encode()
                )
                sock.settimeout(1.5)
                started = time.time()
                try:
                    reply = sock.recv(4096)
                except TimeoutError:
                    sock.close()
                    self.fail("an unsigned object write waited for the declared body")
                sock.close()
                self.assertLess(time.time() - started, 1.5)
                self.assertIn(b"403", reply.split(b"\r\n", 1)[0])
                saved = json.loads(Path(state).read_text())
                self.assertEqual(saved.get("objects", {}).get(key), original)

                sock = socket.create_connection((host, port), timeout=2)
                sock.sendall(
                    f"PUT /api/object/{key} HTTP/1.1\r\n"
                    f"Host: 127.0.0.1\r\n"
                    f"Content-Length: {100 * 1024 * 1024 + 1}\r\n"
                    f"\r\n".encode()
                )
                sock.settimeout(1.5)
                try:
                    oversized = sock.recv(4096)
                except TimeoutError:
                    sock.close()
                    self.fail("an oversized object write waited for the declared body")
                sock.close()
                self.assertIn(b"413", oversized.split(b"\r\n", 1)[0])
                saved = json.loads(Path(state).read_text())
                self.assertEqual(saved.get("objects", {}).get(key), original)

                expires = int(time.time()) + 600
                sig = hmac.new(
                    b"relay-test-secret", f"PUT:{key}:{expires}".encode(), hashlib.sha256
                ).hexdigest()
                body = b"signed-package"
                request = urllib.request.Request(
                    self.base + f"/api/object/{key}?expires={expires}&method=PUT&sig={sig}",
                    data=body, method="PUT",
                    headers={"Content-Type": "application/zip"},
                )
                with self.opener.open(request) as stored:
                    self.assertEqual(stored.status, 200)
                saved = json.loads(Path(state).read_text())
                self.assertEqual(
                    base64.b64decode(saved["objects"][key]), body)

    def test_object_route_refuses_the_compiled_signing_secret(self) -> None:
        self.get(f"/play?k={TOKEN}")
        key = "submissions/seller-1/x/package.zip"
        expires = int(time.time()) + 600
        payload = f"GET:{key}:{expires}".encode()
        sig = hmac.new(b"enedi-local-signing-secret", payload, hashlib.sha256).hexdigest()
        with patch.dict(os.environ, {"DM_PLATFORM_LIVE": "0"}):
            os.environ.pop("DM_PLATFORM_SIGNING_SECRET", None)
            code, _, body = self.get(
                f"/api/object/{key}?expires={expires}&method=GET&sig={sig}")
            self.assertEqual(code, 403)
            self.assertIn(b"DM_PLATFORM_SIGNING_SECRET", body)


class TestRoleScopedLaunch(unittest.TestCase):
    """Host credential alone may switch scenarios from /play when invites are scoped."""

    def setUp(self) -> None:
        self.build = tempfile.TemporaryDirectory()
        root = Path(self.build.name)
        (root / "index.html").write_text(INDEX)
        (root / "app.js").write_text("export default async function init() {}")
        (root / "app_bg.wasm").write_bytes(b"\0asm\1\0\0\0")
        self.env = patch.dict(os.environ, {"DM_STUDIO_WEB": str(root)})
        self.env.start()
        self.host = "host-scoped-token"
        self.guest = "guest-scoped-token"
        self.app = build_app(
            os.path.join(SCENARIOS, "the_haunting.yaml"), db=":memory:", campaign_id="scoped",
            provider=ScriptedProvider(["."]), seed=1, token=self.host, guest_token=self.guest)
        self.httpd = make_server(self.app, "127.0.0.1", 0)
        self.base = f"http://127.0.0.1:{self.httpd.server_address[1]}"
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def tearDown(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()
        self.env.stop()
        self.build.cleanup()

    def _opener(self):
        return urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))

    def _get(self, opener, path: str) -> int:
        with opener.open(self.base + path) as reply:
            return reply.status

    def _post(self, opener, path: str, body: dict) -> tuple[int, dict]:
        request = urllib.request.Request(
            self.base + path, data=json.dumps(body).encode(), method="POST",
            headers={"Content-Type": "application/json"})
        try:
            with opener.open(request) as reply:
                return reply.status, json.loads(reply.read())
        except urllib.error.HTTPError as err:
            return err.code, json.loads(err.read())

    def test_host_play_launches_and_guest_cannot(self) -> None:
        host = self._opener()
        self.assertEqual(self._get(host, f"/play?k={self.host}"), 200)
        code, body = self._post(host, "/api/launch", {
            "file": "nightmare_dicebound.yaml", "fresh": False,
        })
        self.assertEqual(code, 200, body)
        self.assertEqual(body.get("running_file"), "nightmare_dicebound.yaml")

        guest = self._opener()
        self.assertEqual(self._get(guest, f"/join?k={self.guest}"), 200)
        code, body = self._post(guest, "/api/launch", {
            "file": "the_haunting.yaml", "fresh": False,
        })
        self.assertEqual(code, 403, body)
        self.assertIn("gm", body.get("error", "").lower())


if __name__ == "__main__":
    unittest.main()
