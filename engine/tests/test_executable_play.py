"""P1A-12. Each remaining executable collection has to change a later play.

The inventory in test_executable_fields.py still covers difficulty, an item
cost, a condition, a reaction allowance, a card effect, visibility, a clock
threshold, and a shared engine value. This file covers every rules collection
the editable schema marks executable. A refused action leaves the opening
state in place.
"""

import json
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path

from tests.host import call, seat
from tests.steps import document


def executable_fields():
    """Rules collections the published authoring schema marks executable."""
    document = call("authoring_schema")
    rules = document["$defs"]["Rules"]["properties"]
    return tuple(
        name
        for name, prop in rules.items()
        if prop.get("x-enedi-role") == "executable"
    )


FIELDS = executable_fields()


def blank():
    return {
        "format": "authoring_v2",
        "presentation": {
            "title": "Fields",
            "labels": {},
            "advice": ["Leave this."],
            "panels": [],
        },
        "rules": {
            "owners": [
                {"id": "ada", "scope": "character"},
                {"id": "bo", "scope": "character"},
                {"id": "port", "scope": "location"},
                {"id": "lamp", "scope": "object"},
                {"id": "table", "scope": "global"},
            ],
            "fields": [
                {"id": "might", "owner": "ada", "initial": {"number": 2}},
                {"id": "other", "owner": "ada", "initial": {"number": 1}},
            ],
            "facts": [],
            "tracks": [{"id": "harm", "owner": "ada", "min": 0, "max": 6, "initial": 0}],
            "resources": [
                {"id": "oil", "owner": "ada", "min": 0, "max": 9, "initial": 2},
                {"id": "spare", "owner": "bo", "min": 0, "max": 9, "initial": 0},
            ],
            "dice": [{
                "id": "coin",
                "owner": "ada",
                "faces": [
                    {"value": {"number": 2}, "weight": 1},
                    {"value": {"number": 4}, "weight": 1},
                ],
            }],
            "zones": [{"id": "hand", "owner": "ada", "visibility": "owner", "capacity": 2}],
            "cards": [],
            "decks": [{
                "id": "kit",
                "owner": "ada",
                "zone": "ada.zone.hand",
                "cards": ["lamp.template.blade"],
            }],
            "object_types": [{"id": "weapon", "owner": "lamp", "fields": ["ada.field.might"]}],
            "templates": [{
                "id": "blade",
                "owner": "lamp",
                "object_type": "lamp.type.weapon",
                "abilities": [{
                    "id": "swing",
                    "window": "action",
                    "costs": [],
                    "effects": [{
                        "op": "adjust",
                        "account": "ada.track.harm",
                        "delta": {"literal": 1},
                    }],
                }],
            }],
            "places": [],
            "connections": [],
            "climates": [],
            "conditions": [],
            "clocks": [],
            "tables": [],
            "values": [],
            "procedures": [],
            "actions": [],
            "seats": [
                {"id": "player", "owner": "ada", "role": "player"},
                {"id": "player", "owner": "bo", "role": "player"},
            ],
            "book_entries": [],
            "book_links": [],
        },
    }


def act(doc, steps, *, owner="ada", ident="act", seat=None, **extra):
    seat = seat or f"{owner}.seat.player"
    procedure = {
        "id": ident,
        "owner": owner,
        "access": "player",
        "automation_level": "automated",
        "steps": steps,
    }
    procedure.update(extra)
    doc["rules"]["procedures"].append(procedure)
    doc["rules"]["actions"].append({
        "id": ident,
        "owner": owner,
        "procedure": f"{owner}.procedure.{ident}",
        "seat": seat,
    })
    return doc


def command(seat="ada.seat.player", action="ada.action.act", positions=None, **extra):
    case = {
        "seed": 1,
        "commands": [{
            "kind": "play",
            "seat": seat,
            "action": action,
            "positions": list(positions or []),
        }],
    }
    case.update(extra)
    return case


def harm(amount):
    return {"op": "effect", "effect": {
        "op": "adjust", "account": "ada.track.harm", "delta": {"literal": amount},
    }}


def check(against):
    return {
        "op": "check",
        "die": "ada.die.coin",
        "against": against,
        "capture": "roll",
        "output": "ok",
    }


def swing():
    return {"op": "invoke", "ability": "lamp.template.blade.ability.swing", "window": "action"}


def _owners():
    def doc(scope):
        body = blank()
        body["rules"]["owners"][0]["scope"] = scope
        return act(body, [harm(1)])
    return ("owners", doc("character"), command(), doc("object"), command())


def _fields():
    def doc(number):
        body = blank()
        body["rules"]["fields"][0]["initial"]["number"] = number
        return act(body, [check({"read": "ada.field.might"})])
    case = command(positions=[1])
    return ("fields", doc(2), case, doc(3), deepcopy(case))


def _facts():
    def doc(owner):
        body = blank()
        body["rules"]["facts"] = [{"id": "chart", "owner": owner}]
        return act(
            body,
            [harm(1)],
            available={"kind": "fact", "fact": f"{owner}.fact.chart"},
        )
    return (
        "facts",
        doc("ada"),
        command(facts=["ada.fact.chart"]),
        doc("bo"),
        command(facts=["bo.fact.chart"]),
    )


def _tracks():
    def doc(maximum):
        body = blank()
        body["rules"]["tracks"][0]["max"] = maximum
        return act(body, [harm(1)])
    return ("tracks", doc(6), command(), doc(0), command())


def _resources():
    def doc(initial):
        body = blank()
        body["rules"]["resources"][0]["initial"] = initial
        return act(
            body,
            [harm(1)],
            costs=[{"account": "ada.resource.oil", "amount": {"literal": 1}}],
        )
    return ("resources", doc(2), command(), doc(0), command())


def _dice():
    def doc(face):
        body = blank()
        body["rules"]["dice"][0]["faces"] = [{"value": {"number": face}, "weight": 1}]
        return act(body, [check({"literal": 4})])
    case = command(positions=[1])
    return ("dice", doc(4), case, doc(1), deepcopy(case))


def _cards():
    def doc(icons):
        body = blank()
        body["rules"]["cards"] = [{
            "id": "notes",
            "owner": "ada",
            "label": "Notes",
            "icons": {"scroll": icons},
        }]
        return act(body, [{
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "ada.track.harm",
                "delta": {
                    "read": "ada.card.notes",
                    "reading": "icons",
                    "at": "scroll",
                },
            },
        }])
    return ("cards", doc(2), command(), doc(0), command())


def _zones():
    def doc(visibility):
        body = blank()
        body["rules"]["zones"][0]["visibility"] = visibility
        return act(body, [swing()], owner="bo", ident="draw", seat="bo.seat.player")
    case = command(seat="bo.seat.player", action="bo.action.draw")
    return ("zones", doc("public"), case, doc("owner"), deepcopy(case))


def _decks():
    def doc(cards):
        body = blank()
        body["rules"]["decks"][0]["cards"] = cards
        return act(body, [swing()])
    return (
        "decks",
        doc(["lamp.template.blade"]),
        command(),
        doc([]),
        command(),
    )


def _object_types():
    def doc(fields):
        body = blank()
        body["rules"]["object_types"][0]["fields"] = fields
        body["rules"]["templates"][0]["abilities"][0]["effects"] = [{
            "op": "adjust",
            "account": "ada.track.harm",
            "delta": {"read": "ada.field.might"},
        }]
        return act(body, [swing()])
    return (
        "object_types",
        doc(["ada.field.might"]),
        command(),
        doc(["ada.field.other"]),
        command(),
    )


def _templates():
    def doc(amount):
        body = blank()
        body["rules"]["templates"][0]["abilities"][0]["effects"][0]["delta"] = {"literal": amount}
        return act(body, [swing()])
    return ("templates", doc(1), command(), doc(3), command())


def _road(body, amount=None, cost=0):
    body["rules"]["places"] = [
        {"id": "pier", "owner": "port", "on_enter": []},
        {"id": "ship", "owner": "port", "on_enter": (
            [{"op": "adjust", "account": "ada.track.harm", "delta": {"literal": amount}}]
            if amount is not None else []
        )},
    ]
    costs = []
    if cost:
        costs = [{"account": "ada.resource.oil", "amount": {"literal": cost}}]
    body["rules"]["connections"] = [{
        "id": "board",
        "owner": "port",
        "from": "port.place.pier",
        "to": "port.place.ship",
        "costs": costs,
    }]
    return act(body, [{"op": "travel", "connection": "port.connection.board"}])


def _places():
    case = command(locations={"ada": "port.place.pier"})
    return ("places", _road(blank(), amount=1), case, _road(blank(), amount=3), deepcopy(case))


def _connections():
    case = command(locations={"ada": "port.place.pier"})
    return (
        "connections",
        _road(blank(), cost=1),
        case,
        _road(blank(), cost=5),
        deepcopy(case),
    )


def _climates():
    def doc(delta):
        body = blank()
        body["rules"]["climates"] = [{
            "id": "fog",
            "owner": "port",
            "modifiers": [{"target": "ada.field.might", "delta": {"literal": delta}}],
        }]
        return act(body, [check({"read": "ada.field.might"})])
    case = command(positions=[1], climates=["port.climate.fog"])
    return ("climates", doc(0), case, doc(1), deepcopy(case))


def _conditions():
    def doc(delta):
        body = blank()
        body["rules"]["conditions"] = [{
            "id": "hurt",
            "owner": "ada",
            "modifiers": [{"target": "ada.field.might", "delta": {"literal": delta}}],
            "turns": 1,
        }]
        return act(body, [
            {"op": "effect", "effect": {"op": "apply", "condition": "ada.condition.hurt"}},
            check({"read": "ada.field.might"}),
        ])
    case = command(positions=[1])
    return ("conditions", doc(0), case, doc(2), deepcopy(case))


def _clocks():
    def doc(segments):
        body = blank()
        body["rules"]["clocks"] = [{
            "id": "tide",
            "owner": "port",
            "segments": segments,
            "complete": [{
                "op": "adjust", "account": "ada.track.harm", "delta": {"literal": 1},
            }],
        }]
        return act(body, [{"op": "tick", "clock": "port.clock.tide", "amount": {"literal": 1}}])
    return ("clocks", doc(1), command(), doc(2), command())


def _tables():
    def doc(text):
        body = blank()
        body["rules"]["tables"] = [{
            "id": "odds",
            "owner": "port",
            "min": 1,
            "max": 1,
            "rows": [{"low": 1, "high": 1, "result": {"text": text}}],
        }]
        return act(body, [{"op": "lookup", "table": "port.table.odds", "input": {"literal": 1}}])
    return ("tables", doc("even"), command(), doc("odd"), command())


def _values():
    def doc(number):
        body = blank()
        body["rules"]["values"] = [{
            "id": "bonus",
            "owner": "ada",
            "initial": {"number": number},
        }]
        return act(body, [check({"read": "ada.value.bonus"})])
    case = command(positions=[1])
    return ("values", doc(2), case, doc(4), deepcopy(case))


def _procedures():
    return ("procedures", act(blank(), [harm(1)]), command(), act(blank(), [harm(3)]), command())


def _actions():
    def doc(target):
        body = blank()
        act(body, [harm(1)], ident="small")
        act(body, [harm(3)], ident="large")
        body["rules"]["actions"] = [{
            "id": "act",
            "owner": "ada",
            "procedure": f"ada.procedure.{target}",
            "seat": "ada.seat.player",
        }]
        return body
    case = command()
    return ("actions", doc("small"), case, doc("large"), deepcopy(case))


def _seats():
    def doc(seat_id):
        body = blank()
        body["rules"]["seats"][0]["id"] = seat_id
        return act(body, [harm(1)], seat=f"ada.seat.{seat_id}")
    return ("seats", doc("player"), command(), doc("hero"), command())


def _book_entries():
    def doc(chapter):
        body = blank()
        body["rules"]["book_entries"] = [{"chapter": chapter, "id": "act"}]
        body["rules"]["book_links"] = [{
            "procedure": "ada.procedure.act",
            "chapter": chapter,
            "entry": "act",
        }]
        return act(body, [harm(1)])
    return ("book_entries", doc("play"), command(), doc("gm"), command())


def _book_links():
    def doc(linked):
        body = blank()
        body["rules"]["book_entries"] = [{"chapter": "gm", "id": "act"}]
        if linked:
            body["rules"]["book_links"] = [{
                "procedure": "ada.procedure.act",
                "chapter": "gm",
                "entry": "act",
            }]
        return act(body, [harm(1)])
    return ("book_links", doc(False), command(), doc(True), command())


def scenarios():
    built = [
        _owners(), _fields(), _facts(), _tracks(), _resources(), _dice(), _cards(), _zones(),
        _decks(), _object_types(), _templates(), _places(), _connections(),
        _climates(), _conditions(), _clocks(), _tables(), _values(),
        _procedures(), _actions(), _seats(), _book_entries(), _book_links(),
    ]
    return built


def play(doc, case):
    return call("rehearse", doc, case)["receipts"][0]


def signature(receipt):
    trace = receipt.get("trace") or []
    return (
        receipt["accepted"],
        receipt.get("reason"),
        receipt["state"]["balances"],
        receipt["state"].get("locations") or {},
        receipt.get("outputs") or {},
        [event.get("result") for event in trace if "result" in event],
        [event.get("book") for event in trace if "book" in event],
    )


def opening(doc):
    balances = {}
    for kind, rows in (("track", doc["rules"]["tracks"]), ("resource", doc["rules"]["resources"])):
        for row in rows:
            balances[f"{row['owner']}.{kind}.{row['id']}"] = row["initial"]
    return balances


def with_choice(doc, case):
    """Stop after the authored effect so the author store can reopen the same play."""
    doc = deepcopy(doc)
    played = case["commands"][0]
    action = next(
        row for row in doc["rules"]["actions"]
        if f"{row['owner']}.action.{row['id']}" == played["action"]
    )
    owner, _kind, local = action["procedure"].split(".")
    procedure = next(
        row for row in doc["rules"]["procedures"]
        if row["owner"] == owner and row["id"] == local
    )
    procedure["steps"].append({
        "op": "choice",
        "seat": played["seat"],
        "prompt": "Note it?",
        "options": [
            {"id": "yes", "label": "Yes", "effects": []},
            {"id": "no", "label": "No", "effects": []},
        ],
    })
    return doc


class TestExecutablePlay(unittest.TestCase):
    def test_each_authored_field_changes_play(self):
        """P1A-12. Mutating the field changes a later play, and a refusal keeps state."""
        shown = {}
        for name, left_doc, left_case, right_doc, right_case in scenarios():
            left = play(left_doc, left_case)
            right = play(right_doc, right_case)
            shown[name] = (signature(left), signature(right))
            self.assertNotEqual(shown[name][0], shown[name][1], name)
            for doc, case, receipt in (
                (left_doc, left_case, left),
                (right_doc, right_case, right),
            ):
                if receipt["accepted"]:
                    continue
                self.assertEqual(receipt["state"]["balances"], opening(doc), name)
                if "locations" in case:
                    self.assertEqual(receipt["state"]["locations"], case["locations"], name)
        self.assertEqual(set(shown), set(FIELDS))

    def test_an_unrelated_play_stays_when_a_field_changes(self):
        """P1A-12. An unrelated consumer is unchanged, and advice stays presentation."""
        def document(might, scope="character", advice="Leave this."):
            body = blank()
            body["presentation"]["advice"] = [advice]
            body["rules"]["owners"][0]["scope"] = scope
            body["rules"]["fields"][0]["initial"]["number"] = might
            act(body, [check({"read": "ada.field.might"})], ident="search")
            act(body, [check({"literal": 1})], ident="glance")
            act(
                body,
                [harm_for("bo.resource.spare")],
                owner="bo",
                ident="keep",
                seat="bo.seat.player",
            )
            return body

        low = document(2)
        high = document(5)
        search = command(action="ada.action.search", positions=[1])
        glance = command(action="ada.action.glance", positions=[2])
        keep = command(seat="bo.seat.player", action="bo.action.keep")
        self.assertTrue(play(low, search)["outputs"]["ok"])
        self.assertFalse(play(high, search)["outputs"]["ok"])
        self.assertEqual(play(low, glance)["outputs"], play(high, glance)["outputs"])
        self.assertTrue(play(high, glance)["outputs"]["ok"])

        noted = document(2, advice="Look in the hall.")
        self.assertEqual(call("author", low)["digest"], call("author", noted)["digest"])
        self.assertEqual(play(low, search)["outputs"], play(noted, search)["outputs"])
        self.assertEqual(play(low, glance)["outputs"], play(noted, glance)["outputs"])

        blocked = document(2, scope="object")
        refused = play(blocked, search)
        self.assertFalse(refused["accepted"])
        self.assertEqual(refused["state"]["balances"], opening(blocked))
        self.assertEqual(play(blocked, keep)["state"]["balances"]["bo.resource.spare"], 1)
        self.assertEqual(play(low, keep)["state"]["balances"]["bo.resource.spare"], 1)

    def test_an_authored_field_survives_save_and_reopen(self):
        """P1A-12. The edit survives save and reload and still changes play."""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        for name, left_doc, left_case, right_doc, right_case in scenarios():
            left = play(left_doc, left_case)
            right = play(right_doc, right_case)
            self.assertNotEqual(signature(left), signature(right), name)
            for label, doc, case, direct in (
                ("left", left_doc, left_case, left),
                ("right", right_doc, right_case, right),
            ):
                saved = self._reopen(root / f"{name}-{label}.json", doc, case, direct)
                self.assertEqual(signature(saved), signature(direct), f"{name} {label}")

    def _reopen(self, path, doc, case, direct):
        """Save the book and what was played, open both again, and finish the play."""
        waits = direct["accepted"]
        stored = {"document": with_choice(doc, case) if waits else doc, "case": case}
        path.write_text(json.dumps(stored), encoding="utf-8")
        kept = json.loads(path.read_text(encoding="utf-8"))
        opened = play(kept["document"], kept["case"])
        self.assertEqual(opened, play(stored["document"], stored["case"]))
        if not waits:
            self.assertFalse(opened["accepted"])
            return opened
        self.assertEqual(opened["pending"]["prompt"], "Note it?")
        seat = case["commands"][0]["seat"]
        kept["case"]["commands"].append({"kind": "answer", "seat": seat, "ticket": 1, "option": "yes"})
        return call("rehearse", kept["document"], kept["case"])["receipts"][-1]


def harm_for(account):
    return {"op": "effect", "effect": {
        "op": "adjust", "account": account, "delta": {"literal": 1},
    }}
