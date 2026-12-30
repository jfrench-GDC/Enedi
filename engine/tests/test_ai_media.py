"""M5 AI and media: offline play, missing models, cancel, retry, and validation.

A human-led game runs with no provider. Provider output is a proposal. A
failed, cancelled, or refused proposal leaves the campaign unchanged.
"""
from __future__ import annotations

import json
import os
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from dmcore.audio import resolve_loop, safe_name, store_loop
from dmcore.author import apply_scenario_ops, read_document
from dmcore.portraits import safe_name as portrait_safe_name
from dmcore.provider import (
    Provider,
    ScriptedProvider,
    build_provider,
    cancel_provider,
    clear_provider_cancel,
    gate_actions,
    player_wants_to_glance,
    player_wants_to_move,
    player_wants_to_search,
    player_wants_to_take,
)
from dmcore.session import Session, execute_action
from dmcore.voice import ParakeetTranscriber
from tests._util import make_campaign, signature

from ._util import copy_scenario

DOCK = os.path.join(os.path.dirname(__file__), "python_games", "scenarios", "nightmare_dicebound.yaml")


class _FailingProvider(Provider):
    name = "failing"

    def chat(self, messages, *, system=None, **kwargs):
        from dmcore.provider import ProviderResponse
        return ProviderResponse(narration="", actions=[], raw="", error="provider failed")


class TestHumanLedWithoutAI(unittest.TestCase):
    def test_a_human_led_game_runs_without_a_model(self):
        sc, eng, _ = make_campaign()
        sess = Session(sc, eng, provider=None, manual=True)
        before = signature(eng.campaign)
        tr = sess.turn("@transfer pc halven ring")
        self.assertFalse(tr.rejections)
        self.assertTrue(eng.has_item("halven", "ring"))
        self.assertNotEqual(before, signature(eng.campaign))
        refused = sess.turn("@transfer pc halven ring")
        self.assertTrue(refused.rejections)
        self.assertTrue(eng.has_item("halven", "ring"))


class TestProviderBoundary(unittest.TestCase):
    def test_offline_scripted_provider_needs_no_model(self):
        provider = build_provider("offline")
        self.assertIsInstance(provider, ScriptedProvider)
        reply = provider.chat([{"role": "user", "content": "hello"}])
        self.assertTrue(reply.narration)
        self.assertEqual(reply.actions, [])

    def test_missing_local_model_degrades_to_offline(self):
        old = os.environ.get("DM_OLLAMA_URL")
        os.environ["DM_OLLAMA_URL"] = "http://127.0.0.1:9"
        try:
            provider = build_provider("ollama", auto_local=True)
        finally:
            if old is None:
                os.environ.pop("DM_OLLAMA_URL", None)
            else:
                os.environ["DM_OLLAMA_URL"] = old
        self.assertIsInstance(provider, ScriptedProvider)

    def test_provider_output_cannot_author_state_or_bypass_validation(self):
        sc, eng, _ = make_campaign()
        execute_action({"type": "transfer", "from": "pc", "to": "halven", "item": "ring"}, eng)
        before = signature(eng.campaign)
        raw = (
            "The ring is already gone.\n"
            "```json\n"
            '{"actions": ['
            '{"type": "transfer", "from": "pc", "to": "halven", "item": "ring"},'
            '{"type": "look", "campaign": {"hp": 0}, "authoritative": true},'
            '{"hp": 1}'
            "]}\n"
            "```"
        )
        narration, actions = Provider.parse_actions(raw)
        self.assertEqual([a.get("type") for a in actions], ["transfer"])
        self.assertEqual(gate_actions(actions + [{"campaign": {"hp": 0}}]), actions)
        sess = Session(sc, eng, provider=ScriptedProvider([raw]), manual=False)
        tr = sess.turn("I try to give the ring again.")
        self.assertTrue(tr.rejections)
        self.assertEqual(before, signature(eng.campaign))
        self.assertIn("already gone", narration)

    def test_catalog_action_types_from_main_survive_the_provider_gate(self):
        raw = (
            "The contest starts.\n"
            "```json\n"
            '{"actions": ['
            '{"type": "opposed", "actor": "pc", "target": "halven", "ability": "Spot Hidden"},'
            '{"type": "defence", "actor": "pc", "ability": "Dodge"},'
            '{"type": "stress", "actor": "pc"}'
            "]}\n"
            "```"
        )
        narration, actions = Provider.parse_actions(raw)
        self.assertEqual([a.get("type") for a in actions], ["opposed", "defence", "stress"])
        self.assertEqual(
            [a.get("type") for a in gate_actions(actions)],
            ["opposed", "defence", "stress"],
        )
        self.assertIn("contest starts", narration)

    def test_a_prose_fence_keeps_later_narration(self):
        raw = (
            "The lamp holds.\n"
            "```\n"
            "just prose\n"
            "```\n"
            "The door stays shut.\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```\n"
            "The fog does not part."
        )
        narration, actions = Provider.parse_actions(raw)
        self.assertEqual([a.get("type") for a in actions], ["look"])
        self.assertIn("lamp holds", narration)
        self.assertIn("door stays shut", narration)
        self.assertNotIn("does not part", narration)

    def test_a_fence_keeps_backticks_inside_a_json_string(self):
        raw = (
            "The lamp holds.\n"
            "```json\n"
            '{"note": "see ``` here", "actions": [{"type": "look", "actor": "pc"}]}\n'
            "```\n"
            "The fog does not part."
        )
        narration, actions = Provider.parse_actions(raw)
        self.assertEqual([a.get("type") for a in actions], ["look"])
        self.assertIn("lamp holds", narration)
        self.assertNotIn("does not part", narration)
        self.assertNotIn("```", narration)

    def test_an_unclosed_fence_brace_keeps_later_narration(self):
        raw = (
            "The lamp holds.\n"
            "```json\n"
            "{not json\n"
            "```\n"
            "The door stays shut.\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```\n"
            "The fog does not part."
        )
        narration, actions = Provider.parse_actions(raw)
        self.assertEqual([a.get("type") for a in actions], ["look"])
        self.assertIn("lamp holds", narration)
        self.assertIn("door stays shut", narration)
        self.assertNotIn("does not part", narration)
        self.assertNotIn("```", narration)

    def test_a_fence_brace_that_closes_after_the_fence_keeps_later_narration(self):
        raw = (
            "The lamp holds.\n"
            "```json\n"
            '{"note": "oops"\n'
            "```\n"
            "The door stays shut.\n"
            "```json\n"
            '{"actions": [{"type": "look", "actor": "pc"}]}\n'
            "```\n"
            "The fog does not part."
        )
        narration, actions = Provider.parse_actions(raw)
        self.assertEqual([a.get("type") for a in actions], ["look"])
        self.assertIn("lamp holds", narration)
        self.assertIn("door stays shut", narration)
        self.assertNotIn("does not part", narration)
        self.assertNotIn("```", narration)

    def test_intent_phrases_need_word_boundaries(self):
        self.assertTrue(player_wants_to_glance("see what"))
        self.assertFalse(player_wants_to_glance("see whatever"))
        self.assertTrue(player_wants_to_search("into the fog"))
        self.assertFalse(player_wants_to_search("into the fogbank"))
        self.assertTrue(player_wants_to_take("pick up the lamp"))
        self.assertFalse(player_wants_to_take("unpick up the lamp"))
        self.assertTrue(player_wants_to_move("return today"))
        self.assertFalse(player_wants_to_move("ago backward"))

    def test_provider_failure_leaves_the_campaign_unchanged(self):
        sc, eng, _ = make_campaign()
        before = signature(eng.campaign)
        sess = Session(sc, eng, provider=_FailingProvider(), manual=False)
        tr = sess.turn("I look around.")
        self.assertTrue(tr.rejections)
        self.assertIn("provider failed", tr.rejections[0]["reason"])
        self.assertEqual(before, signature(eng.campaign))

    def test_cancelling_a_provider_call_leaves_the_campaign_unchanged(self):
        sc, eng, _ = make_campaign()
        before = signature(eng.campaign)
        cancel_provider()
        try:
            provider = ScriptedProvider(["You take the ring."])
            sess = Session(sc, eng, provider=provider, manual=False)
            tr = sess.turn("I wait.")
            self.assertTrue(tr.rejections)
            self.assertIn("cancelled", tr.rejections[0]["reason"])
            self.assertEqual(before, signature(eng.campaign))
        finally:
            clear_provider_cancel()
        self.assertEqual(provider.chat([]).narration, "You take the ring.")

    def test_http_provider_retries_then_reports_failure(self):
        hits = {"n": 0}

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                hits["n"] += 1
                length = int(self.headers.get("Content-Length") or 0)
                if length:
                    self.rfile.read(length)
                self.send_response(500)
                self.end_headers()
                self.wfile.write(b'{"error":"overloaded"}')

            def log_message(self, format, *args):
                return

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            from dmcore.provider import OllamaProvider
            provider = OllamaProvider(base_url=f"http://127.0.0.1:{server.server_address[1]}", timeout=2)
            reply = provider.chat([{"role": "user", "content": "hello"}], retries=1)
            self.assertTrue(reply.error)
            self.assertEqual(reply.actions, [])
            self.assertGreaterEqual(hits["n"], 2)
        finally:
            server.shutdown()
            server.server_close()

    def test_http_cancel_during_a_successful_call_leaves_the_campaign_unchanged(self):
        started = threading.Event()

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                length = int(self.headers.get("Content-Length") or 0)
                if length:
                    self.rfile.read(length)
                started.set()
                threading.Event().wait(0.25)
                body = b'{"message":{"content":"You take the ring."}}'
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, format, *args):
                return

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        sc, eng, _ = make_campaign()
        before = signature(eng.campaign)
        try:
            from dmcore.provider import OllamaProvider
            provider = OllamaProvider(
                base_url=f"http://127.0.0.1:{server.server_address[1]}",
                timeout=2,
            )
            sess = Session(sc, eng, provider=provider, manual=False)

            def cancel_when_started():
                started.wait(2)
                cancel_provider()

            canceller = threading.Thread(target=cancel_when_started)
            canceller.start()
            tr = sess.turn("I wait.")
            canceller.join()
            self.assertTrue(tr.rejections)
            self.assertIn("cancelled", tr.rejections[0]["reason"])
            self.assertEqual(before, signature(eng.campaign))
        finally:
            clear_provider_cancel()
            server.shutdown()
            server.server_close()


class TestAssistAndMedia(unittest.TestCase):
    def test_assist_cannot_write_campaign_state(self):
        tmp = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(tmp))
        path = copy_scenario(DOCK, tmp, "dock.yaml")
        before = read_document(path)
        result = apply_scenario_ops(
            [{"op": "upsert", "collection": "locations", "write_state": True, "id": "vestry"}],
            path=path,
            commit=True,
        )
        try:
            import enedi_core  # noqa: F401
            core = True
        except ImportError:
            core = False
        if core:
            self.assertFalse(result["ok"])
            self.assertEqual(read_document(path)["locations"], before["locations"])
            self.assertEqual(result["document"]["locations"], before["locations"])

    def test_missing_voice_model_is_a_clear_failure(self):
        voice = ParakeetTranscriber(model_dir="/no/such/parakeet", fetch=False)
        self.assertFalse(voice.status()["ok"])
        result = voice.transcribe_bytes(b"RIFFfake", "audio/wav")
        self.assertFalse(result["ok"])

    def test_audio_path_cannot_leave_the_scenario_folder(self):
        self.assertIsNone(safe_name("../secrets.txt"))
        self.assertEqual(safe_name("Bell (loop).ogg"), "Bell-loop.ogg")
        self.assertEqual(portrait_safe_name("Mara (dock).png"), "Mara-dock.png")
        folder = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(folder))
        path = os.path.join(folder, "scene.yaml")
        open(path, "w", encoding="utf-8").write("id: scene\n")
        saved = store_loop(path, "The Bell.ogg", b"OggSfake")
        self.assertEqual(saved["id"], "The-Bell.ogg")
        self.assertIsNone(resolve_loop(path, "../../etc/passwd"))


if __name__ == "__main__":
    unittest.main()
