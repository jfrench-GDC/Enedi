"""The same authored numbers through the Python runner, the Rust executor, and rehearsal.

Rehearsal walks an authoring ruleset. Live play walks a procedure document.
The comparison is the outcome: success, margin, a refused payment, and the
balance left behind. A missing wheel skips the Rust half and still runs Python.
"""

import copy
import json
import tempfile
import unittest
from pathlib import Path

from dmcore.procedures import ProcedureError, construct, document, resume, run

_SCENARIO = Path(__file__).resolve().parents[2] / "core" / "tests" / "reaction_scenario.json"
_FACES = {"glance": [4], "search": [4]}


def _cell(result, *parts):
    key = json.dumps(list(parts))
    if key not in result["values"]:
        raise AssertionError(f"missing {key} in {sorted(result['values'])}")
    return result["values"][key]


def _reaction_ruleset(oil=2):
    document_body = json.loads(_SCENARIO.read_text(encoding="utf-8"))
    document_body["rules"]["resources"][0]["initial"] = oil
    return document_body


def _reaction_case(option, *, include_guard=True):
    search = {
        "kind": "play",
        "seat": "ada.seat.player",
        "action": "ada.action.search",
        "positions": [4, 4],
    }
    if not include_guard:
        commands = [
            search,
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": option},
            {"kind": "end_turn"},
        ]
    else:
        commands = [
            {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.sealed"},
            {
                "kind": "play",
                "seat": "bo.seat.player",
                "action": "ada.action.search",
                "positions": [4, 4],
            },
            search,
            {"kind": "answer", "seat": "bo.seat.player", "ticket": 3, "option": option},
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 3, "option": "later"},
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 3, "option": option},
            {"kind": "end_turn"},
        ]
    return {"seed": 1, "commands": commands}


def _reaction_live(oil=2):
    """The procedure document for the same numbers the authoring scenario rehearses."""
    glance = construct(
        "glance", "Glance",
        [
            {
                "op": "roll", "as": "glance", "count": {"lit": 1}, "sides": 6, "mode": "sum",
                "against": {"lit": 4},
            },
            {"op": "set", "name": "seen", "type": "boolean", "value": {
                "calc": "gte", "of": [{"read": "glance", "reading": "margin"}, {"lit": 0}],
            }},
        ],
        outputs=[{"name": "seen", "type": "boolean"}],
    )
    search = construct(
        "search", "Search",
        [
            {"op": "call", "procedure": "glance", "as": "glance"},
            {
                "op": "roll", "as": "search", "count": {"lit": 1}, "sides": 6, "mode": "sum",
                "against": {"lit": 5},
            },
            {"op": "set", "name": "found", "type": "boolean", "value": {
                "calc": "gte", "of": [{"read": "search", "reading": "margin"}, {"lit": 0}],
            }},
            {
                "op": "wait", "kind": "reaction", "procedure": "brace", "optional": True,
                "prompt": "Play a reaction or pass.",
            },
            {"op": "condition", "id": "wet", "duration": {"turns": 1}},
            {"op": "advance", "track": "tide", "amount": {"lit": 1}},
        ],
        outputs=[
            {"name": "found", "type": "boolean"},
            {"name": "seen", "type": "boolean"},
        ],
        available={"calc": "gte", "of": [{"ref": "resource.oil"}, {"lit": 0}]},
    )
    search["player_action"] = True
    search["automation_level"] = "automated"
    brace = construct(
        "brace", "Brace",
        [{"op": "adjust", "track": "light", "amount": {"lit": 1}}],
        cost=[{"resource": "oil", "amount": 1}],
    )
    sealed = construct(
        "sealed", "Sealed",
        [{"op": "adjust", "resource": "oil", "amount": {"lit": -1}}],
        cost=[{"resource": "oil", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.oil"}, {"lit": 3}]},
    )
    sealed["player_action"] = True
    sealed["automation_level"] = "automated"
    return document(
        [glance, search, brace, sealed],
        revision="reaction-parity",
        resources=[
            {"id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": oil, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9, "initial": 7, "owner": "shared"},
            {"id": "stake", "label": "Stake", "min": 0, "max": 9, "initial": 4, "owner": "opponent"},
        ],
        tracks=[
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1},
            {"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0},
        ],
    )


def _timing_live(window, oil=2):
    """The same search, with the reaction wait opened as a before or after window."""
    body = _reaction_live(oil)
    prompt = {
        "before": "Play before this step or pass.",
        "after": "Play after this step or pass.",
    }[window]
    for procedure in body["procedures"]:
        if procedure["id"] != "search":
            continue
        for step in procedure["steps"]:
            if step.get("op") == "wait":
                step["kind"] = window
                step["prompt"] = prompt
    return body


def _live(against, *, bonus=0, cost=0, oil=2):
    steps = []
    conditions = None
    if bonus:
        steps.append({"op": "condition", "id": "wet"})
        conditions = [{"id": "wet", "label": "Wet", "modifiers": [
            {"target": "search", "delta": bonus},
        ]}]
    steps.extend([
        {"op": "roll", "as": "check", "count": {"lit": 1}, "sides": 6, "against": {"lit": against}},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": "gte", "of": [{"read": "check", "reading": "margin"}, {"lit": 0}],
        }},
    ])
    procedure = construct(
        "search", "Search", steps,
        outputs=[{"name": "success", "type": "boolean"}],
        cost=[{"resource": "oil", "amount": cost}] if cost else None,
    )
    procedure["automation_level"] = "automated"
    resources = [{
        "id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": oil, "owner": "shared",
    }]
    return document([procedure], revision="parity", resources=resources, conditions=conditions)


def _ruleset(against, *, shift=0, cost=0, oil=2):
    """A rehearsal of the same check. A climate shifts the difficulty the roll is read against."""
    climates = []
    case_climates = []
    if shift:
        climates.append({
            "id": "fog", "owner": "table",
            "modifiers": [{"target": "table.field.mark", "delta": {"literal": shift}}],
        })
        case_climates.append("table.climate.fog")
    mark = against
    return {
        "format": "authoring_v2",
        "presentation": {"title": "Parity", "labels": {}, "advice": [], "panels": []},
        "rules": {
            "owners": [{"id": "table", "scope": "global"}],
            "fields": [{"id": "mark", "owner": "table", "initial": {"number": mark}}],
            "facts": [], "tracks": [],
            "resources": [{
                "id": "oil", "owner": "table", "min": 0, "max": 9, "initial": oil,
            }],
            "dice": [{"id": "d6", "owner": "table", "faces": [
                {"value": {"number": face}, "weight": 1} for face in range(1, 7)
            ]}],
            "zones": [], "decks": [], "object_types": [], "templates": [],
            "places": [], "connections": [], "climates": climates,
            "conditions": [], "clocks": [], "tables": [], "values": [],
                "procedures": [{
                "id": "search", "owner": "table", "access": "player",
                "automation_level": "automated",
                "costs": [{"account": "table.resource.oil", "amount": {"literal": cost}}] if cost else [],
                "steps": [{
                    "op": "check", "die": "table.die.d6",
                    "against": {"read": "table.field.mark"},
                    "capture": "roll", "output": "ok",
                }],
            }],
            "actions": [{
                "id": "search", "owner": "table", "procedure": "table.procedure.search",
                "seat": "table.seat.player",
            }],
            "seats": [{"id": "player", "owner": "table", "role": "player"}],
            "book_entries": [], "book_links": [],
        },
    }, {
        "seed": 1,
        "climates": case_climates,
        "commands": [{
            "kind": "play", "seat": "table.seat.player", "action": "table.action.search",
            "positions": [4],
        }],
    }


def _margin(result):
    return result["captures"]["check"]["readings"]["margin"]


class TestLiveParity(unittest.TestCase):
    def test_difficulty_cost_and_condition_agree(self):
        rust = self._rust()
        for against in (4, 5):
            python = run(_live(against), "search", force={"check": [4]})
            self.assertEqual(python["outputs"]["success"], against == 4)
            self.assertEqual(_margin(python), 4 - against)
            if rust is not None:
                played = rust(_live(against), "search", force={"check": [4]})
                self.assertEqual(played["outputs"]["success"], python["outputs"]["success"])
                self.assertEqual(_margin(played), _margin(python))
                self.assertEqual(played["status"], python["status"])

        plain = run(_live(4, bonus=0), "search", force={"check": [3]})
        helped = run(_live(4, bonus=1), "search", force={"check": [3]})
        self.assertEqual(plain["outputs"]["success"], False)
        self.assertEqual(helped["outputs"]["success"], True)
        self.assertEqual(_margin(plain), -1)
        self.assertEqual(_margin(helped), 0)
        if rust is not None:
            rust_plain = rust(_live(4, bonus=0), "search", force={"check": [3]})
            rust_helped = rust(_live(4, bonus=1), "search", force={"check": [3]})
            self.assertEqual(rust_plain["outputs"]["success"], False)
            self.assertEqual(rust_helped["outputs"]["success"], True)
            self.assertEqual(_margin(rust_plain), _margin(plain))
            self.assertEqual(_margin(rust_helped), _margin(helped))

        paid = run(_live(4, cost=1), "search", force={"check": [4]})
        refused = run(_live(4, cost=3), "search", force={"check": [4]})
        self.assertEqual(paid["status"], "completed")
        self.assertEqual(self._oil(paid), 1)
        self.assertEqual(refused["status"], "refused")
        self.assertEqual(self._oil(refused), 2)
        if rust is not None:
            rust_paid = rust(_live(4, cost=1), "search", force={"check": [4]})
            rust_refused = rust(_live(4, cost=3), "search", force={"check": [4]})
            self.assertEqual(rust_paid["status"], "completed")
            self.assertEqual(self._oil(rust_paid), 1)
            self.assertEqual(rust_refused["status"], "refused")
            self.assertEqual(self._oil(rust_refused), 2)

    def test_rehearsal_matches_the_live_margin_and_the_refused_payment(self):
        rust = self._rust_module()
        if rust is None:
            self.skipTest("the Rust core is not installed")
        from dmcore.core_bridge import rehearse_authoring

        for against in (4, 5):
            live = run(_live(against), "search", force={"check": [4]})
            document_body, case = _ruleset(against)
            case["commands"][0]["positions"] = [against and 4]
            played = rehearse_authoring(document_body, case)
            receipt = played["receipts"][0]
            self.assertTrue(receipt["accepted"], receipt.get("reason"))
            self.assertEqual(receipt["outputs"]["ok"], live["outputs"]["success"])
            self.assertEqual(receipt["captures"]["roll"]["readings"]["margin"], _margin(live))

        # A climate of -1 on a difficulty of 4 is the same margin as a +1 roll bonus.
        live = run(_live(4, bonus=1), "search", force={"check": [3]})
        document_body, case = _ruleset(4, shift=-1)
        case["commands"][0]["positions"] = [3]
        played = rehearse_authoring(document_body, case)
        receipt = played["receipts"][0]
        self.assertTrue(receipt["accepted"], receipt.get("reason"))
        self.assertEqual(receipt["outputs"]["ok"], True)
        self.assertEqual(receipt["captures"]["roll"]["readings"]["margin"], 0)
        self.assertEqual(_margin(live), 0)

        paid_doc, paid_case = _ruleset(4, cost=1)
        paid_case["commands"][0]["positions"] = [4]
        paid = rehearse_authoring(paid_doc, paid_case)
        self.assertTrue(paid["receipts"][0]["accepted"], paid["receipts"][0].get("reason"))
        self.assertEqual(paid["receipts"][0]["state"]["balances"]["table.resource.oil"], 1)

        refused_doc, refused_case = _ruleset(4, cost=3)
        refused_case["commands"][0]["positions"] = [4]
        refused = rehearse_authoring(refused_doc, refused_case)
        self.assertFalse(refused["receipts"][0]["accepted"])
        self.assertEqual(refused["receipts"][0]["state"]["balances"]["table.resource.oil"], 2)

    def test_guard_nested_call_reaction_and_expiry_agree(self):
        """One scenario: a refusing guard, a nested return, a reaction, then expiry.

        Requirement 11. The check formula was already shared. This is the
        remaining gap: the same mechanical outcome through the Python runner,
        the Rust live executor, and rehearsal.
        """
        rust = self._rust()
        module = self._rust_module()
        if rust is None or module is None:
            self.skipTest("the Rust core is not installed")
        from dmcore.authoring_rehearsal import answer_rehearsal, reopen_rehearsal, save_rehearsal
        from dmcore.core_bridge import PYTHON, RUST, rehearse_authoring, resume as resume_core, tick

        for oil, spent in ((2, 1), (0, 0)):
            body = _reaction_live(oil)
            refused = run(body, "sealed", {}, actor="ada")
            rust_refused = rust(body, "sealed", actor="ada")
            self._guard_holds(refused, oil)
            self._guard_holds(rust_refused, oil)
            self.assertEqual(rust_refused["status"], refused["status"])
            other = run(body, "sealed", {}, actor="bo")
            self.assertEqual(other["status"], "refused")
            self.assertEqual(_cell(other, "bo", "oil"), oil)
            self.assertNotIn('"ada"', json.dumps(list(other["values"])))
            self.assertEqual(_cell(other, "shared", "mark"), 7)
            self.assertEqual(_cell(other, "opponent", "stake"), 4)

            paused = run(body, "search", {}, force=_FACES, actor="ada")
            rust_paused = rust(body, "search", force=_FACES, actor="ada")
            self._pause_holds(paused, oil)
            self._pause_holds(rust_paused, oil)

            played = resume(copy.deepcopy(paused), {"reaction": "brace"})
            replayed = resume(copy.deepcopy(paused), {"reaction": "brace"})
            passed = resume(copy.deepcopy(paused), {"reaction": "pass"})
            rust_played = resume_core(RUST, copy.deepcopy(rust_paused), {"reaction": "brace"})
            rust_replayed = resume_core(RUST, copy.deepcopy(rust_paused), {"reaction": "brace"})
            rust_passed = resume_core(RUST, copy.deepcopy(rust_paused), {"reaction": "pass"})
            for result in (played, replayed, rust_played, rust_replayed):
                self._finished(result, oil=oil - spent, light=1 + spent, wet=True)
            for result in (passed, rust_passed):
                self._finished(result, oil=oil, light=1, wet=True)
            # Reloading the finished session does not pay the reaction again.
            for executor, done in ((PYTHON, played), (RUST, rust_played)):
                reloaded = resume_core(executor, copy.deepcopy(done), {"reaction": "brace"})
                self.assertEqual(_cell(reloaded, "ada", "oil"), oil - spent)
                later = tick(executor, done)
                self.assertEqual(later["conditions"], [])
                self.assertEqual(_cell(later, "ada", "oil"), oil - spent)
                self.assertEqual(_cell(later, "track", "light"), 1 + spent)
                self.assertEqual(_cell(later, "track", "tide"), 1)
                self.assertEqual(_cell(later, "shared", "mark"), 7)
                self.assertEqual(_cell(later, "opponent", "stake"), 4)
                self.assertNotIn('"bo"', json.dumps(list(later["values"])))

            rules = _reaction_ruleset(oil)
            option = "play"
            told = rehearse_authoring(rules, _reaction_case(option))
            again = rehearse_authoring(rules, _reaction_case(option))
            self.assertEqual(again, told)
            sealed, wrong, pending, stolen, unknown, done, expired = told["receipts"]
            self.assertEqual(sealed["reason"], "Requirement not met")
            self.assertFalse(sealed["accepted"])
            self._rehearsal_still(sealed, oil, light=1, tide=0, wet=False)
            self.assertEqual(wrong["reason"], "Wrong seat")
            self.assertEqual(wrong["state"], sealed["state"])
            self.assertEqual(pending["pending"]["window"], "reaction")
            self.assertEqual(pending["pending"]["prompt"], "Play a reaction or pass.")
            self.assertEqual(
                [row["id"] for row in pending["pending"]["options"]],
                ["play", "pass"],
            )
            self._rehearsal_still(pending, oil, light=1, tide=0, wet=False)
            self.assertEqual(stolen["reason"], "Wrong seat")
            self.assertEqual(stolen["pending"], pending["pending"])
            self.assertEqual(unknown["reason"], "Unknown option")
            self._rehearsal_still(unknown, oil, light=1, tide=0, wet=False)
            self._rehearsal_done(done, oil=oil - spent, light=1 + spent, wet=True)
            self._rehearsal_balances(expired, oil - spent, 1 + spent, 1, False)
            self.assertTrue(expired["accepted"])
            self.assertTrue(any(row.get("expired") == "ada.condition.wet" for row in expired["trace"]))

            passed_case = rehearse_authoring(rules, _reaction_case("pass", include_guard=False))
            held, skipped, cleared = passed_case["receipts"]
            self.assertEqual(held["pending"]["options"][1]["id"], "pass")
            self._rehearsal_done(skipped, oil=oil, light=1, wet=True)
            self._rehearsal_balances(cleared, oil, 1, 1, False)

        # The interruption reloads and the answer spends once.
        rules = _reaction_ruleset(2)
        opening = {
            "seed": 1,
            "commands": [{
                "kind": "play",
                "seat": "ada.seat.player",
                "action": "ada.action.search",
                "positions": [4, 4],
            }],
        }
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "cases.sqlite"
            saved = save_rehearsal(path, rules, opening)
            self.assertEqual(reopen_rehearsal(path, saved["id"]), saved)
            self.assertEqual(saved["receipt"]["state"]["balances"]["ada.resource.oil"], 2)
            finished = answer_rehearsal(
                path, saved["id"], seat="ada.seat.player", ticket=1, option="play",
            )
            self.assertEqual(finished["receipt"]["state"]["balances"]["ada.resource.oil"], 1)
            self.assertEqual(finished["receipt"]["state"]["balances"]["table.resource.mark"], 7)
            self.assertEqual(finished["receipt"]["state"]["balances"]["bo.resource.oil"], 2)
            with self.assertRaises(ProcedureError) as raised:
                answer_rehearsal(
                    path, saved["id"], seat="ada.seat.player", ticket=1, option="play",
                )
            self.assertIn("No pending choice", str(raised.exception))
            restored = reopen_rehearsal(path, saved["id"])
            self.assertEqual(restored["receipt"]["state"]["balances"]["ada.resource.oil"], 1)
            self.assertEqual(restored, finished)

    def test_before_and_after_rehearsal_pauses_and_spends_once(self):
        """A before or after window pauses in rehearsal and resumes with play or pass.

        Play spends once. Pass spends nothing. An unpaid play keeps the parent.
        Reloading the finished answer does not spend again.
        """
        if self._rust_module() is None:
            self.skipTest("the Rust core is not installed")
        from dmcore.authoring_rehearsal import answer_rehearsal, reopen_rehearsal, save_rehearsal
        from dmcore.core_bridge import rehearse_authoring
        from dmcore.procedures import ProcedureError

        prompts = {
            "before": "Play before this step or pass.",
            "after": "Play after this step or pass.",
        }
        for window, prompt in prompts.items():
            rules = _reaction_ruleset(2)
            rules["rules"]["templates"][0]["abilities"][0]["window"] = window
            rules["rules"]["procedures"][1]["steps"][2]["window"] = window
            opening = {
                "seed": 1,
                "commands": [{
                    "kind": "play",
                    "seat": "ada.seat.player",
                    "action": "ada.action.search",
                    "positions": [4, 4],
                }],
            }
            paused = rehearse_authoring(rules, opening)["receipts"][0]
            self.assertEqual(paused["pending"]["window"], window)
            self.assertEqual(paused["pending"]["prompt"], prompt)
            self.assertEqual(
                [row["id"] for row in paused["pending"]["options"]],
                ["play", "pass"],
            )
            self._rehearsal_still(paused, 2, light=1, tide=0, wet=False)

            stolen = rehearse_authoring(rules, {
                "seed": 1,
                "commands": [
                    *opening["commands"],
                    {"kind": "answer", "seat": "bo.seat.player", "ticket": 1, "option": "play"},
                ],
            })["receipts"][1]
            self.assertEqual(stolen["reason"], "Wrong seat")
            self.assertEqual(stolen["pending"], paused["pending"])
            self._rehearsal_still(stolen, 2, light=1, tide=0, wet=False)

            played = rehearse_authoring(rules, _reaction_case("play", include_guard=False))
            again = rehearse_authoring(rules, _reaction_case("play", include_guard=False))
            self.assertEqual(again, played)
            held, done, expired = played["receipts"]
            self.assertEqual(held["pending"]["window"], window)
            self._rehearsal_still(held, 2, light=1, tide=0, wet=False)
            self._rehearsal_done(done, oil=1, light=2, wet=True)
            self._rehearsal_balances(expired, 1, 2, 1, False)

            passed = rehearse_authoring(rules, _reaction_case("pass", include_guard=False))
            _, skipped, cleared = passed["receipts"]
            self._rehearsal_done(skipped, oil=2, light=1, wet=True)
            self._rehearsal_balances(cleared, 2, 1, 1, False)

            broke = _reaction_ruleset(0)
            broke["rules"]["templates"][0]["abilities"][0]["window"] = window
            broke["rules"]["procedures"][1]["steps"][2]["window"] = window
            unpaid = rehearse_authoring(broke, _reaction_case("play", include_guard=False))
            self._rehearsal_done(unpaid["receipts"][1], oil=0, light=1, wet=True)

            with tempfile.TemporaryDirectory() as folder:
                path = Path(folder) / "cases.sqlite"
                saved = save_rehearsal(path, rules, opening)
                self.assertEqual(reopen_rehearsal(path, saved["id"]), saved)
                self.assertEqual(saved["receipt"]["pending"]["window"], window)
                self.assertEqual(saved["receipt"]["state"]["balances"]["ada.resource.oil"], 2)
                finished = answer_rehearsal(
                    path, saved["id"], seat="ada.seat.player", ticket=1, option="play",
                )
                self.assertEqual(finished["receipt"]["state"]["balances"]["ada.resource.oil"], 1)
                self.assertEqual(finished["receipt"]["state"]["balances"]["ada.track.light"], 2)
                self.assertEqual(finished["receipt"]["state"]["balances"]["table.resource.mark"], 7)
                self.assertEqual(finished["receipt"]["state"]["balances"]["bo.resource.oil"], 2)
                with self.assertRaises(ProcedureError) as raised:
                    answer_rehearsal(
                        path, saved["id"], seat="ada.seat.player", ticket=1, option="play",
                    )
                self.assertIn("No pending choice", str(raised.exception))
                restored = reopen_rehearsal(path, saved["id"])
                self.assertEqual(restored["receipt"]["state"]["balances"]["ada.resource.oil"], 1)
                self.assertEqual(restored, finished)

    def test_before_and_after_live_matches_rehearsal(self):
        """The live procedure executor pauses on the same window rehearsal does.

        Play spends once. Pass spends nothing. A payment that does not fit
        leaves the parent result. A refused answer leaves the pause in place.
        """
        rust = self._rust()
        if rust is None or self._rust_module() is None:
            self.skipTest("the Rust core is not installed")
        from dmcore.core_bridge import RUST, apply_command, rehearse_authoring, resume as resume_core, tick
        from dmcore.procedures import ProcedureError

        prompts = {
            "before": "Play before this step or pass.",
            "after": "Play after this step or pass.",
        }
        for window, prompt in prompts.items():
            for oil, spent in ((2, 1), (0, 0)):
                body = _timing_live(window, oil)
                paused = rust(body, "search", force=_FACES, actor="ada")
                self._pause_holds(paused, oil)
                self.assertEqual(paused["waiting"]["window"], window)
                self.assertEqual(paused["waiting"]["prompt"], prompt)
                self.assertEqual(paused["waiting"]["handles"], ["play", "pass"])
                self.assertEqual(paused["waiting"]["recipient"], "ada")

                with self.assertRaises(ProcedureError) as wrong:
                    resume_core(RUST, copy.deepcopy(paused), {"option": "play", "actor": "bo"})
                self.assertEqual(str(wrong.exception), "Wrong seat")
                with self.assertRaises(ProcedureError) as unknown:
                    resume_core(RUST, copy.deepcopy(paused), {"option": "later", "actor": "ada"})
                self.assertEqual(str(unknown.exception), "Unknown option")
                self._pause_holds(paused, oil)
                with self.assertRaises(ProcedureError) as ended:
                    apply_command(RUST, paused["session"], {"schema": 1, "type": "end_turn"})
                self.assertIn("Resolve the open choice", str(ended.exception))
                self._pause_holds(paused, oil)

                played = resume_core(RUST, copy.deepcopy(paused), {"option": "play", "actor": "ada"})
                replayed = resume_core(RUST, copy.deepcopy(paused), {"reaction": "play"})
                passed = resume_core(RUST, copy.deepcopy(paused), {"option": "pass", "actor": "ada"})
                self._finished(played, oil=oil - spent, light=1 + spent, wet=True)
                self._finished(replayed, oil=oil - spent, light=1 + spent, wet=True)
                self._finished(passed, oil=oil, light=1, wet=True)
                reloaded = resume_core(RUST, copy.deepcopy(played), {"option": "play", "actor": "ada"})
                self.assertEqual(_cell(reloaded, "ada", "oil"), oil - spent)
                later = tick(RUST, played)
                self.assertEqual(later["conditions"], [])
                self.assertEqual(_cell(later, "ada", "oil"), oil - spent)
                self.assertEqual(_cell(later, "track", "light"), 1 + spent)
                self.assertEqual(_cell(later, "track", "tide"), 1)
                self.assertEqual(_cell(later, "shared", "mark"), 7)
                self.assertEqual(_cell(later, "opponent", "stake"), 4)
                self.assertNotIn('"bo"', json.dumps(list(later["values"])))

                rules = _reaction_ruleset(oil)
                rules["rules"]["templates"][0]["abilities"][0]["window"] = window
                rules["rules"]["procedures"][1]["steps"][2]["window"] = window
                rehearsed = rehearse_authoring(rules, _reaction_case("play", include_guard=False))
                self._rehearsal_done(rehearsed["receipts"][1], oil=oil - spent, light=1 + spent, wet=True)
                skipped = rehearse_authoring(rules, _reaction_case("pass", include_guard=False))
                self._rehearsal_done(skipped["receipts"][1], oil=oil, light=1, wet=True)

    def test_a_campaign_restart_resumes_a_before_or_after_window_once(self):
        """A saved campaign reopens on the same before or after window.

        Play spends once. Pass spends nothing. A payment that does not fit is
        not kept. A wrong seat, an unknown answer, or ending the turn leaves
        the saved table unchanged. The balances match rehearsal.
        """
        if self._rust_module() is None:
            self.skipTest("the Rust core is not installed")
        from unittest.mock import Mock, patch

        from dmcore import systems
        from dmcore.core_bridge import rehearse_authoring
        from dmcore.state import StateStore

        prompts = {
            "before": "Play before this step or pass.",
            "after": "Play after this step or pass.",
        }
        overlay = tempfile.TemporaryDirectory()
        self.addCleanup(overlay.cleanup)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        path = str(Path(folder.name) / "camp.sqlite")
        with patch.object(systems, "OVERLAY_DIR", Path(overlay.name)):
            for window, prompt in prompts.items():
                for option, oil, spent, light in (
                    ("play", 2, 1, 2),
                    ("pass", 2, 0, 1),
                    ("play", 0, 0, 1),
                ):
                    rules = _reaction_ruleset(oil)
                    rules["rules"]["templates"][0]["abilities"][0]["window"] = window
                    rules["rules"]["procedures"][1]["steps"][2]["window"] = window
                    rehearsed = rehearse_authoring(
                        rules, _reaction_case(option, include_guard=False),
                    )
                    self._rehearsal_done(
                        rehearsed["receipts"][1], oil=oil - spent, light=light, wet=True,
                    )

                    campaign_id = f"timing-{window}-{option}-{oil}"
                    store = StateStore(path, enable_mirror=False)
                    try:
                        self._restart_window(
                            store, window, prompt, option, oil, spent, light, campaign_id,
                            Mock(),
                        )
                    finally:
                        store.close()

    def _restart_window(self, store, window, prompt, option, oil, spent, light, campaign_id, roller):
        from dmcore import core_bridge
        from dmcore.engine import EngineError
        from dmcore.procedure_play import panel
        from dmcore.session import execute_action

        engine = self._open_timing_campaign(store, _timing_live(window, oil), campaign_id)
        roller.roll.return_value.total = 4
        engine.roller = roller
        with core_bridge.python_gameplay_disabled():
            started = execute_action({
                "type": "kernel_action", "actor": "ada", "action": "search",
            }, engine)
            self.assertEqual(started["outcome"]["id"], "waiting", window)
            self.assertEqual(started["outcome"]["label"], prompt, window)
            self._window_holds(engine, window, prompt, oil)
            engine = self._reopen_campaign(store, campaign_id)
            self._window_holds(engine, window, prompt, oil)
            offered = {
                row["id"]: row["blocked"]
                for row in panel(engine, engine.campaign.entities["ada"])["actions"]
            }
            # A reaction the seat cannot pay for is shown with the reason.
            self.assertEqual(offered["play"], "" if oil else "Insufficient Oil")
            self.assertEqual(offered["pass"], "")
            self.assertIn("Resolve the open choice", offered["end-turn"])
            other = [
                row["id"]
                for row in panel(engine, engine.campaign.entities["bo"])["actions"]
            ]
            self.assertNotIn("play", other)
            self.assertNotIn("pass", other)
            held = self._game(engine)
            with self.assertRaises(EngineError) as wrong:
                execute_action({
                    "type": "kernel_action", "actor": "bo", "action": "play",
                }, engine)
            self.assertEqual(str(wrong.exception), "Wrong seat")
            with self.assertRaises(EngineError) as unknown:
                execute_action({
                    "type": "kernel_action", "actor": "ada", "action": "later",
                }, engine)
            self.assertEqual(str(unknown.exception), "Unknown option")
            with self.assertRaises(EngineError) as ended:
                execute_action({
                    "type": "kernel_action", "actor": "ada", "action": "end-turn",
                }, engine)
            self.assertIn("Resolve the open choice", str(ended.exception))
            self.assertEqual(self._game(engine), held)
            engine = self._reopen_campaign(store, campaign_id)
            self.assertEqual(self._game(engine), held)
            done = execute_action({
                "type": "kernel_action", "actor": "ada", "action": option,
                "command_id": f"resume-{window}-{option}-{oil}",
            }, engine)
            self.assertNotEqual(done["outcome"]["id"], "waiting")
            self._window_spent(engine, oil=oil - spent, light=light)
            engine = self._reopen_campaign(store, campaign_id)
            self._window_spent(engine, oil=oil - spent, light=light)
            again = execute_action({
                "type": "kernel_action", "actor": "ada", "action": option,
                "command_id": f"resume-{window}-{option}-{oil}",
            }, engine)
            self.assertTrue(again.get("duplicate"))
            self._window_spent(engine, oil=oil - spent, light=light)
            with self.assertRaises(EngineError):
                execute_action({
                    "type": "kernel_action", "actor": "ada", "action": option,
                }, engine)
            self._window_spent(engine, oil=oil - spent, light=light)

    def _open_timing_campaign(self, store, doc, campaign_id):
        from dmcore import systems
        from dmcore.dice import Roller
        from dmcore.engine import Engine
        from dmcore.scenario import Scenario

        systems.save_profile({
            "id": "timing-restart", "name": "Timing", "family": "blank",
            "procedures": doc, "procedures_intent": "replace",
        })
        document = {
            "id": campaign_id, "title": "Room", "ruleset": "timing-restart",
            "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "ada", "name": "Ada", "hp": 10},
                {"id": "bo", "name": "Bo", "hp": 10},
            ],
            "facts": [],
        }
        scenario = Scenario.from_dict(document)
        built = scenario.build_campaign(campaign_id, seed=1)
        built.seed = 1
        built.deterministic = True
        built.play_source = "human"
        built.scenario_revision = store.upsert_scenario_version(
            campaign_id, document, source="play",
        )
        store.create_campaign(built)
        return Engine(built, store=store, roller=Roller(seed=1))

    def _reopen_campaign(self, store, campaign_id):
        from dmcore.dice import roller_from_campaign
        from dmcore.engine import Engine

        campaign = store.load_campaign(campaign_id)
        engine = Engine(campaign, store=store, roller=roller_from_campaign(campaign))
        engine.roller.roll = lambda *_args, **_kwargs: type("Face", (), {"total": 4})()
        return engine

    def _stored(self, engine, owner, name):
        values = (engine.campaign.procedure_state or {}).get("values") or {}
        for key, amount in values.items():
            if json.loads(key) == [owner, name]:
                return amount
        raise AssertionError(f"missing {[owner, name]} in {sorted(values)}")

    def _game(self, engine):
        state = engine.campaign.procedure_state or {}
        return {
            "values": copy.deepcopy(state.get("values")),
            "conditions": copy.deepcopy(state.get("conditions")),
            "pending": copy.deepcopy(state.get("pending")),
            "effects": copy.deepcopy(state.get("effects")),
        }

    def _window_holds(self, engine, window, prompt, oil):
        pending = engine.campaign.procedure_state["pending"]
        pause = pending["session"]["pause"]
        self.assertEqual(pending["actor"], "ada")
        self.assertEqual(pause["kind"], "waiting_reaction")
        self.assertEqual(pause["window"], window)
        self.assertEqual(pause["prompt"], prompt)
        self.assertEqual(pause["procedure"], "brace")
        self.assertEqual(self._stored(engine, "ada", "oil"), oil)
        self.assertEqual(self._stored(engine, "track", "light"), 1)
        self.assertEqual(self._stored(engine, "track", "tide"), 0)
        self.assertEqual(self._stored(engine, "shared", "mark"), 7)
        self.assertEqual(self._stored(engine, "opponent", "stake"), 4)
        self.assertEqual(engine.campaign.procedure_state.get("conditions") or [], [])
        self.assertNotIn("bo", json.dumps(engine.campaign.procedure_state.get("values")))

    def _window_spent(self, engine, *, oil, light):
        self.assertIsNone((engine.campaign.procedure_state or {}).get("pending"))
        self.assertEqual(self._stored(engine, "ada", "oil"), oil)
        self.assertEqual(self._stored(engine, "track", "light"), light)
        self.assertEqual(self._stored(engine, "track", "tide"), 1)
        self.assertEqual(self._stored(engine, "shared", "mark"), 7)
        self.assertEqual(self._stored(engine, "opponent", "stake"), 4)
        wet = engine.campaign.procedure_state.get("conditions") or []
        self.assertEqual([row["id"] for row in wet], ["wet"])
        self.assertEqual(wet[0]["owner"], "ada")
        self.assertNotIn("bo", json.dumps(engine.campaign.procedure_state.get("values")))

    def _guard_holds(self, result, oil):
        self.assertEqual(result["status"], "refused")
        self.assertEqual(_cell(result, "ada", "oil"), oil)
        self.assertEqual(_cell(result, "track", "light"), 1)
        self.assertEqual(_cell(result, "track", "tide"), 0)
        self.assertEqual(_cell(result, "shared", "mark"), 7)
        self.assertEqual(_cell(result, "opponent", "stake"), 4)
        self.assertEqual(result["conditions"], [])
        self.assertNotIn('"bo"', json.dumps(list(result["values"])))

    def _pause_holds(self, result, oil):
        self.assertEqual(result["status"], "waiting_reaction")
        self.assertEqual(_cell(result, "ada", "oil"), oil)
        self.assertEqual(_cell(result, "track", "light"), 1)
        self.assertEqual(_cell(result, "track", "tide"), 0)
        self.assertEqual(result["conditions"], [])
        self.assertEqual(_cell(result, "shared", "mark"), 7)
        self.assertEqual(_cell(result, "opponent", "stake"), 4)

    def _finished(self, result, *, oil, light, wet):
        self.assertEqual(result["status"], "completed")
        self.assertIs(result["outputs"]["found"], False)
        self.assertIs(result["outputs"]["seen"], True)
        self.assertEqual(result["captures"]["glance"]["readings"]["margin"], 0)
        self.assertEqual(result["captures"]["search"]["readings"]["margin"], -1)
        self.assertNotEqual(
            result["outputs"]["found"],
            result["outputs"]["seen"],
        )
        self.assertEqual(_cell(result, "ada", "oil"), oil)
        self.assertEqual(_cell(result, "track", "light"), light)
        self.assertEqual(_cell(result, "track", "tide"), 1)
        self.assertEqual(_cell(result, "shared", "mark"), 7)
        self.assertEqual(_cell(result, "opponent", "stake"), 4)
        self.assertEqual([row["id"] for row in result["conditions"]], ["wet"] if wet else [])
        self.assertNotIn('"bo"', json.dumps(list(result["values"])))

    def _rehearsal_still(self, receipt, oil, *, light, tide, wet):
        self._rehearsal_balances(receipt, oil, light, tide, wet)
        self.assertEqual(receipt["outputs"], {})

    def _rehearsal_done(self, receipt, *, oil, light, wet):
        self.assertTrue(receipt["accepted"], receipt.get("reason"))
        self.assertIs(receipt["outputs"]["found"], False)
        self.assertEqual(receipt["captures"]["inner"]["readings"]["margin"], 0)
        self.assertEqual(receipt["captures"]["outer"]["readings"]["margin"], -1)
        self._rehearsal_balances(receipt, oil, light, 1, wet)

    def _rehearsal_balances(self, receipt, oil, light, tide, wet):
        balances = receipt["state"]["balances"]
        self.assertEqual(balances["ada.resource.oil"], oil)
        self.assertEqual(balances["bo.resource.oil"], 2)
        self.assertEqual(balances["table.resource.mark"], 7)
        self.assertEqual(balances["ada.track.light"], light)
        self.assertEqual(balances["ada.track.tide"], tide)
        wet_id = "ada.condition.wet"
        if wet:
            self.assertEqual(receipt["state"]["conditions"][wet_id], 1)
        else:
            self.assertNotIn(wet_id, receipt["state"]["conditions"])

    def _oil(self, result):
        for key, amount in result["values"].items():
            if key.endswith('"oil"]'):
                return amount
        raise AssertionError("oil")

    def _rust(self):
        if self._rust_module() is None:
            return None
        from dmcore import core_bridge

        def play(body, procedure, **kwargs):
            return core_bridge.run(core_bridge.RUST, body, procedure, **kwargs)

        return play

    def _rust_module(self):
        try:
            import enedi_core
        except ImportError:
            return None
        return enedi_core
