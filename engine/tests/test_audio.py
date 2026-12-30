"""Place loops: a safe file beside the scenario, named on the location, played from /audio."""
from __future__ import annotations

import math
import os
import shutil
import struct
import tempfile
import threading
import unittest
import urllib.error
import urllib.request

from dmcore.audio import list_loops, resolve_loop, safe_name, store_loop
from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app, make_server
from ._util import copy_scenario

DOCK = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml")
TOKEN = "audio-token"


class UnfiledScenarioTests(unittest.TestCase):
    def test_no_audio_without_a_scenario_filename(self):
        for path in ("", "."):
            self.assertIsNone(resolve_loop(path, "footsteps-wood.mp3"))
            self.assertEqual(list_loops(path), [])


def tone() -> bytes:
    frames = b"".join(
        struct.pack("<h", int(2800 * math.sin(2 * math.pi * 440 * i / 8000)))
        for i in range(400)
    )
    header = struct.pack(
        "<4sI4s4sIHHIIHH4sI",
        b"RIFF", 36 + len(frames), b"WAVE", b"fmt ", 16,
        1, 1, 8000, 16000, 2, 16, b"data", len(frames),
    )
    return header + frames


class TestLoopNames(unittest.TestCase):
    def test_a_name_stays_inside_the_audio_folder(self):
        self.assertEqual(safe_name("Slipway Fog.wav"), "Slipway-Fog.wav")
        self.assertEqual(safe_name("Bell (loop).ogg"), "Bell-loop.ogg")
        self.assertEqual(safe_name("../../etc/passwd.mp3"), "passwd.mp3")
        self.assertIsNone(safe_name("../secrets.txt"))
        self.assertIsNone(safe_name("notes.pdf"))
        self.assertIsNone(safe_name(".wav"))

    def test_a_stored_loop_is_the_file_the_location_names(self):
        folder = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, folder)
        path = os.path.join(folder, "scene.yaml")
        open(path, "w", encoding="utf-8").write("id: scene\n")
        saved = store_loop(path, "The Bell.ogg", b"OggSfake")
        self.assertEqual(saved["id"], "The-Bell.ogg")
        self.assertEqual(resolve_loop(path, "../The-Bell.ogg").read_bytes(), b"OggSfake")
        self.assertIsNone(resolve_loop(path, "../../etc/passwd"))
        self.assertEqual(list_loops(path), [{"id": "The-Bell.ogg", "name": "The-Bell.ogg"}])


class TestLoopServer(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.mkdtemp()
        self.path = copy_scenario(DOCK, self.tmp, "dock.yaml")
        self.app = build_app(
            self.path, db=":memory:", campaign_id="audio",
            provider=ScriptedProvider(["The fog holds."]),
            seed=1, token=TOKEN,
        )
        self.httpd = make_server(self.app, "127.0.0.1", 0)
        self.port = self.httpd.server_address[1]
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor())

    def tearDown(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()
        self.app.store.close()
        shutil.rmtree(self.tmp)

    def _url(self, path: str) -> str:
        return f"http://127.0.0.1:{self.port}{path}"

    def _login(self) -> None:
        self.opener.open(self._url(f"/?k={TOKEN}")).read()

    def test_an_uploaded_loop_plays_for_the_place_that_names_it(self):
        self._login()
        body = tone()
        req = urllib.request.Request(
            self._url("/api/audio?name=Slipway%20fog.wav"), data=body,
            headers={"Content-Type": "audio/wav"}, method="POST")
        saved = self.opener.open(req)
        self.assertEqual(saved.status, 200)
        loc = self.app.scenario.location("the-dock")
        loc.ambience = "Slipway-fog.wav"
        state = self.opener.open(self._url("/api/state"))
        import json
        payload = json.loads(state.read().decode("utf-8"))
        self.assertEqual(payload["location"]["ambience"], "/audio/Slipway-fog.wav")
        self.assertEqual(payload["location"]["music"], "")
        played = self.opener.open(self._url("/audio/Slipway-fog.wav"))
        self.assertEqual(played.headers.get("Content-Type"), "audio/wav")
        self.assertEqual(played.read(), body)
        with self.assertRaises(urllib.error.HTTPError) as caught:
            self.opener.open(self._url("/audio/../../etc/passwd"))
        self.assertEqual(caught.exception.code, 404)
        listed = json.loads(self.opener.open(self._url("/api/audio")).read().decode("utf-8"))
        self.assertEqual(listed["files"][0]["id"], "Slipway-fog.wav")

    def test_surface_footsteps_resolve_beside_the_scenario(self):
        # Copy the real footstep file into the temp scenario audio folder.
        src = os.path.join(os.path.dirname(DOCK), "nightmare_dicebound.audio",
                           "footsteps-mud.mp3")
        if not os.path.isfile(src):
            self.skipTest("footsteps-mud.mp3 not present")
        audio_dir = os.path.join(self.tmp, "dock.audio")
        os.makedirs(audio_dir, exist_ok=True)
        shutil.copyfile(src, os.path.join(audio_dir, "footsteps-mud.mp3"))
        loc = self.app.scenario.location("the-dock")
        loc.surface = "mud"
        self._login()
        import json
        payload = json.loads(self.opener.open(self._url("/api/state")).read().decode("utf-8"))
        self.assertEqual(payload["location"]["surface"], "mud")
        self.assertEqual(payload["location"]["footsteps"], "/audio/footsteps-mud.mp3")
        played = self.opener.open(self._url("/audio/footsteps-mud.mp3"))
        self.assertEqual(played.status, 200)
        self.assertGreater(len(played.read()), 1000)

    def test_ambience_layers_stack_urls_and_gains(self):
        audio_dir = os.path.join(self.tmp, "dock.audio")
        os.makedirs(audio_dir, exist_ok=True)
        for name in ("waves.mp3", "creak.mp3"):
            with open(os.path.join(audio_dir, name), "wb") as fh:
                fh.write(tone())
        loc = self.app.scenario.location("the-dock")
        loc.ambience = "waves.mp3"
        loc.ambience_layers = [{"file": "creak.mp3", "gain": 0.28}]
        self._login()
        import json
        payload = json.loads(self.opener.open(self._url("/api/state")).read().decode("utf-8"))
        layers = payload["location"]["ambience_layers"]
        self.assertEqual(layers[0]["url"], "/audio/waves.mp3")
        self.assertEqual(layers[1]["url"], "/audio/creak.mp3")
        self.assertAlmostEqual(layers[1]["gain"], 0.28)
