"""Platform P2: card/icon struggle schema + Rules-editor preview APIs."""
from __future__ import annotations

import json
import tempfile
import threading
import unittest
from copy import deepcopy
from http.cookiejar import CookieJar
from pathlib import Path
from unittest import mock
from urllib.error import HTTPError
from urllib.request import HTTPCookieProcessor, Request, build_opener

from dmcore import kernels, systems, verbs
from dmcore.provider import build_provider
from dmcore.scenario import load_scenario
from dmcore.serve import build_app, make_server
from dmcore.systems import PROFILES


class OverlayCase(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        patch = mock.patch.object(systems, "OVERLAY_DIR", Path(self._tmp.name))
        patch.start()
        self.addCleanup(patch.stop)


class TestStruggleSchema(OverlayCase):
    def test_good_card_struggle_validates_and_saves(self) -> None:
        spec = kernels.validate(kernels.card_starter())
        self.assertIn("card_struggle", spec)
        self.assertEqual(set(spec["card_struggle"]["icons"]), {"scroll", "tentacle"})
        saved = systems.save_profile({
            "name": "Lantern Struggle", "family": "blank", "kernels": spec,
        })
        self.assertEqual(saved["runtime_status"], "procedures")
        self.assertTrue(saved["engine"])
        self.assertEqual(saved["kernels"]["card_struggle"]["hand"], ["lantern_notes"])
        catalog = systems.rulesets_payload()["kernel_catalog"]
        self.assertEqual(set(catalog["icons"]), set(kernels.ICONS))
        self.assertEqual(set(catalog["effects"]), set(kernels.EFFECTS))
        self.assertEqual(
            catalog["templates"]["card_struggle"]["card_struggle"]["icons"],
            ["scroll", "tentacle"],
        )

    def test_unknown_icon_and_effect_are_refused(self) -> None:
        bad_icon = kernels.card_starter()
        bad_icon["card_struggle"]["icons"] = ["scroll", "made_up"]
        with self.assertRaises(ValueError) as raised:
            kernels.validate(bad_icon)
        self.assertRegex(str(raised.exception), r"icons\[1\]")

        bad_effect = kernels.card_starter()
        bad_effect["card_struggle"]["cards"][0]["plays"][0]["win"] = {
            "kind": "reveal_clue",
        }
        with self.assertRaises(ValueError) as raised:
            kernels.validate(bad_effect)
        self.assertIn("win.kind", str(raised.exception))

        # Book-only overlays still refuse unknown icons via verbs, without claiming engine.
        blank = systems.save_profile({"name": "Book Only Struggle", "family": "blank"})
        blank["book"]["sheet"] = [{
            "kind": "card", "title": "Sigil", "type": "Asset", "text": "",
            "icons": ["not_an_icon"],
            "plays": [{"name": "Ward", "cost": "", "icon": "skull",
                       "effect": {"kind": "none"}}],
        }]
        with self.assertRaises(ValueError) as raised:
            systems.save_profile(blank)
        self.assertIn("unknown icon", str(raised.exception))
        self.assertFalse(systems.profile_for(blank["id"], book=True)["engine"])
        self.assertEqual(verbs.CARD_ICONS, frozenset(kernels.ICONS))
        self.assertEqual(verbs.CARD_EFFECT_KINDS, frozenset(kernels.EFFECTS))

    def test_unaffordable_play_preview_refuses(self) -> None:
        spec = kernels.card_starter()
        ok = kernels.preview(spec, "interpret")
        self.assertEqual(ok["outcome"]["id"], "win")
        self.assertEqual(ok["struggle"]["card"], "lantern_notes")

        broke = deepcopy(ok["before"])
        broke["player"] = {"effort": 0, "guard": 5}
        with self.assertRaises(ValueError) as raised:
            kernels.preview(spec, "interpret", balances=broke)
        self.assertIn("Not enough resources", str(raised.exception))

        # Missing card in hand is also refused before any resolve side effects.
        empty_hand = deepcopy(ok["before_hands"])
        empty_hand["player"] = []
        with self.assertRaises(ValueError) as raised:
            kernels.preview(spec, "interpret", hands=empty_hand)
        self.assertIn("Card is not in hand", str(raised.exception))

    def test_clearing_kernels_does_not_claim_engine(self) -> None:
        first = systems.save_profile({
            "name": "Temp Struggle", "family": "blank",
            "kernels": kernels.card_starter(),
        })
        self.assertEqual(first["runtime_status"], "procedures")
        cleared = systems.save_profile({**first, "kernels": None})
        self.assertNotIn("kernels", systems._read_overlay(cleared["id"]) or {})
        self.assertEqual(cleared["runtime_status"], "book_only")
        self.assertFalse(cleared["engine"])

    def test_signal_accord_and_quorum_unaffected(self) -> None:
        for ruleset_id in ("quorum", "dicebound"):
            self.assertIn(ruleset_id, PROFILES)
            profile = systems.profile_for(ruleset_id, book=True)
            verbs.check_book(profile["book"])
            self.assertTrue(profile["engine"])
            self.assertEqual(profile["runtime_status"], "builtin")
            self.assertNotIn("card_struggle", profile.get("kernels") or {})

        scenario = load_scenario(
            str(Path(__file__).resolve().parent / "python_games" / "scenarios" / "signal_accord.yaml")
        )
        self.assertEqual(scenario.ruleset, "quorum")
        issues = [i for i in scenario.validate() if not str(i).startswith("warning:")]
        self.assertEqual(issues, [])


class TestStrugglePreviewAPI(OverlayCase):
    def test_check_and_preview_endpoints(self) -> None:
        root = Path(__file__).resolve().parents[1]
        scenario = root / "scenarios" / "fixtures" / "quorum_minimal.yaml"
        db = Path(self._tmp.name) / "table.db"
        app = build_app(
            str(scenario), db=str(db), campaign_id="struggle-api",
            provider=build_provider("scripted"), seed=0, validate=True, force=True,
            token="host-struggle", guest_token="guest-struggle",
        )
        with make_server(app, "127.0.0.1", 0) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            base = f"http://127.0.0.1:{server.server_port}"
            host = build_opener(HTTPCookieProcessor(CookieJar()))
            guest = build_opener(HTTPCookieProcessor(CookieJar()))

            def post(client, route, data):
                req = Request(
                    base + route,
                    data=json.dumps(data).encode(),
                    headers={"Content-Type": "application/json"},
                )
                try:
                    with client.open(req) as response:
                        return response.status, json.load(response)
                except HTTPError as exc:
                    return exc.code, json.load(exc)

            try:
                with host.open(base + "/gm?k=host-struggle"), guest.open(
                    base + "/join?k=guest-struggle"
                ):
                    pass
                spec = kernels.card_starter()
                code, checked = post(host, "/api/ruleset/check", {"kernels": spec})
                self.assertEqual(code, 200)
                self.assertTrue(checked["ok"])
                self.assertEqual(
                    checked["result"]["card_struggle"]["cards"][0]["id"],
                    "lantern_notes",
                )

                code, preview = post(host, "/api/ruleset/preview", {
                    "kernels": spec, "action": "interpret",
                })
                self.assertEqual(code, 200)
                self.assertEqual(preview["result"]["outcome"]["id"], "win")
                self.assertEqual(
                    preview["result"]["struggle"]["icon"], "scroll",
                )

                broke = deepcopy(preview["result"]["before"])
                broke["player"]["effort"] = 0
                code, refused = post(host, "/api/ruleset/preview", {
                    "kernels": spec, "action": "interpret", "balances": broke,
                })
                self.assertEqual(code, 400)
                self.assertIn("Not enough resources", refused["error"])

                code, guest_denied = post(guest, "/api/ruleset/check", {"kernels": spec})
                self.assertEqual(code, 403)

                bad = deepcopy(spec)
                bad["card_struggle"]["icons"].append("made_up")
                code, invalid = post(host, "/api/ruleset/check", {"kernels": bad})
                self.assertEqual(code, 400)
                self.assertRegex(invalid["error"], r"icons\[")
            finally:
                server.shutdown()


if __name__ == "__main__":
    unittest.main()
