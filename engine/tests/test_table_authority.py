"""A live table and the Rust rules: what is stored, refused, answered and played again."""

import json
import sqlite3
import unittest
from contextlib import contextmanager
from unittest.mock import patch

from tests.host import EngineError, call, execute_action, seat, systems
from tests.steps import construct, document


def _book():
    mark = construct("mark", "Mark", [
        {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 2}},
    ])
    mark["player_action"] = True
    spend = construct("spend", "Spend", [
        {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
    ], cost=[{"resource": "light", "amount": 1}])
    spend["player_action"] = True
    return document(
        [mark, spend],
        revision="authority",
        resources=[{"id": "light", "label": "Light", "initial": 0, "max": 2, "owner": "personal"}],
        conditions=[{
            "id": "frightened", "label": "Frightened",
            "modifiers": [{"target": "mark", "delta": -2}],
        }],
    )


def _reading_light_book():
    """The action reads the current Light balance and then spends one."""
    spend = construct(
        "spend", "Spend",
        [{"op": "set", "name": "seen", "type": "number", "value": {"ref": "input.light"}}],
        inputs=[{"name": "light", "type": "number"}],
        cost=[{"resource": "light", "amount": 1}],
    )
    spend["player_action"] = True
    mark = construct("mark", "Mark", [
        {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
    ])
    mark["player_action"] = True
    return document(
        [spend, mark],
        revision="read-light",
        resources=[{
            "id": "light", "label": "Light", "initial": 2, "max": 2, "owner": "personal",
        }],
    )


def _light_book():
    book = _book()
    gain = construct("gain", "Gain", [
        {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
    ])
    gain["player_action"] = True
    book["procedures"].append(gain)
    return book


def _die_book():
    cast = construct("cast", "Cast", [
        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
        {"op": "set", "name": "face", "type": "number", "value": {"read": "die", "reading": "sum"}},
    ])
    cast["player_action"] = True
    return document([cast], revision="dice")


def _nested_book():
    helper = construct("helper", "Helper", [
        {"op": "set", "name": "n", "type": "number", "value": {"lit": 2}},
    ], outputs=[{"name": "n", "type": "number"}])
    ask = construct("ask", "Ask", [
        {"op": "call", "procedure": "helper", "as": "part"},
        {"op": "advance", "track": "clues", "amount": {"ref": "part"}},
    ])
    ask["player_action"] = True
    return document(
        [ask, helper], revision="nested",
        tracks=[{"id": "clues", "label": "Clues", "initial": 0, "max": 5}],
    )


def _secret_book():
    learn = construct("learn", "Learn", [
        {"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": "map"}},
    ])
    learn["player_action"] = True
    follow = construct("follow", "Follow", [
        {"op": "set", "name": "went", "type": "boolean", "value": {"lit": True}},
    ], available={"fact": "map"})
    follow["player_action"] = True
    return document([learn, follow], revision="secrets")


def _card_book():
    draw = construct("draw", "Draw", [
        {"op": "draw", "from": "deck", "to": "hand", "as": "drawn"},
    ])
    draw["player_action"] = True
    use = construct("use", "Use", [
        {"op": "set", "name": "used", "type": "boolean", "value": {"lit": True}},
    ], available={"after": "draw"})
    use["player_action"] = True
    return document([draw, use], revision="cards", zones=[
        {"id": "deck", "initial": ["lantern"]},
        {"id": "hand", "initial": []},
    ])


def _blank_book():
    """One blank book: a cost, a guard, a nested call, a clock, and a reaction."""
    spend = construct("spend", "Spend", [
        {"op": "set", "name": "note", "type": "boolean", "value": {"lit": True}},
    ], cost=[{"resource": "light", "amount": 1}])
    spend["player_action"] = True
    learn = construct("learn", "Learn", [
        {"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": "map"}},
    ])
    learn["player_action"] = True
    helper = construct("helper", "Helper", [
        {"op": "advance", "track": "clues", "amount": 2},
    ])
    riposte = construct("riposte", "Riposte", [
        {"op": "advance", "track": "clues", "amount": 1},
    ])
    follow = construct("follow", "Follow", [
        {"op": "call", "procedure": "helper", "as": "part"},
        {"op": "wait", "kind": "reaction", "procedure": "riposte", "optional": True,
         "prompt": "Interrupt?"},
    ], available={"fact": "map"})
    follow["player_action"] = True
    mark = construct("mark", "Mark", [
        {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 2}},
    ])
    mark["player_action"] = True
    mark["automation_level"] = "adjudicated"
    return document(
        [spend, learn, helper, riposte, follow, mark],
        revision="blank-proof",
        resources=[{"id": "light", "label": "Light", "initial": 0, "max": 2, "owner": "personal"}],
        tracks=[{"id": "clues", "label": "Clues", "initial": 0, "max": 5}],
        conditions=[{"id": "frightened", "label": "Frightened", "modifiers": []}],
    )


def _number_book():
    ask = construct("ask", "Ask", [
        {"op": "choice", "as": "n", "type": "number", "participant": "gm",
         "prompt": "How many?",
         "external": {
             "domain": {"type": "integer", "min": 1, "max": 6},
             "audience": "gm", "timeout": "hold", "continuation": "resume",
         }},
        {"op": "advance", "track": "clues", "amount": {"ref": "n"}},
    ])
    ask["player_action"] = True
    return document(
        [ask], revision="domain",
        tracks=[{"id": "clues", "label": "Clues", "initial": 0, "max": 6}],
    )


def _held(level):
    book = _book()
    book["procedures"][0]["automation_level"] = level
    book["revision"] = level
    return book


def _search_book(target, light):
    """Page 109, as Studio writes it: a sum, then Insight, then a separate comparison.

    The difficulty stays on ``value.target``. It is not folded onto the roll.
    """
    search = construct(
        "search", "Search a room",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "resource.insight"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "clue", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "clues", "type": "number", "value": {"ref": "resource.clue"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "clues", "type": "number"},
        ],
        cost=[{"resource": "light", "amount": 1}],
    )
    search["player_action"] = True
    return document(
        [search],
        revision="paper-109",
        resources=[
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": int(light), "owner": "personal"},
            {"id": "insight", "label": "Insight", "min": 0, "max": 6, "initial": 1, "owner": "personal"},
            {"id": "clue", "label": "Clue", "min": 0, "max": 99, "initial": 0, "owner": "personal"},
        ],
        values=[{"id": "target", "type": "number", "initial": int(target)}],
    )


def _turns(engine):
    rows = engine.table.session.get("conditions") or []
    return rows[0]["duration"]["turns"] if rows else None


def _log(engine):
    """The commands that the save holds, in the order they were settled."""
    with sqlite3.connect(engine.table.db) as file:
        rows = file.execute("select body from session_command where kind like 'log:%'").fetchall()
    file.close()
    return sorted((json.loads(body) for body, in rows), key=lambda row: row["seq"])


def _ids(engine):
    return [row["request"]["id"] for row in _log(engine)]


@contextmanager
def _no_room_for(engine, command):
    """The save file refuses this one command, as a full disk would."""
    def tell(sql):
        engine.table.flush()
        file = sqlite3.connect(engine.table.db)
        file.executescript(sql)
        file.close()
        engine.table.reload()

    tell("create table if not exists session_command (campaign_id text not null, kind text not null, "
         "id text not null, body text not null, at text, primary key (campaign_id, kind, id));"
         "create trigger no_room before insert on session_command "
         f"when new.id = '{command}' begin select raise(abort, 'no space'); end;")
    yield
    tell("drop trigger no_room;")
    # That command never happened, so playing the campaign again leaves it out.
    engine.table.steps = [step for step in engine.table.steps
                          if (step.get("body") or {}).get("command_id") != command]


class LiveTable(unittest.TestCase):
    def open(self, book, name, party=None, faces=(), facts=None):
        engine = seat(book, name, party=party, faces=faces)
        self.addCleanup(engine.store.close)
        return engine

    def two(self, book, name, **more):
        party = [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
        return self.open(book, name, party=party, **more)

    def play(self, engine, action, command=None, actor="pc", **more):
        return execute_action({"type": "kernel_action", "actor": actor, "action": action,
                               "command_id": command, **more}, engine)

    def refused(self, engine, action, command=None, actor="pc", **more):
        with self.assertRaises(EngineError) as said:
            self.play(engine, action, command, actor, **more)
        return str(said.exception)

    def asked(self, engine):
        """What waits for the GM, as the GM's own desk shows it."""
        return engine.table.ask("gm", "/api/state")["procedure_prompt"]

    def answer(self, engine, value, command, decision=None):
        decision = decision or self.asked(engine)["decision"]
        return engine.table.ask("gm", "/api/gm/act", {
            "op": "procedure_answer", "decision": decision, "value": value, "command_id": command})

    def refused_answer(self, *args, **more):
        with self.assertRaises(EngineError) as said:
            self.answer(*args, **more)
        return str(said.exception)

    def replays(self, engine, *, campaign=None):
        """What Rust says of the same requests played again at a fresh table."""
        def close(table):
            session = table["session"]
            return {**table, "fingerprint": call("fingerprint", {"state": session})}

        kept = campaign or engine.table.campaign
        again = engine.table.replay()
        told = call("replay_traverse", [], {
            "divergences": [], "seated": True, "status": again["status"], "expected_status": kept["status"],
            "final_location": again["current_location"], "expected_location": kept["current_location"],
            "actual": close(again), "recorded": close(kept)})
        return {"ok": told["ok"], "divergences": told["divergences"]}

    # --- answers and receipts

    def test_a_suspended_action_survives_restart_and_a_repeated_answer(self):
        """02. A pinned campaign plays on the Rust table, and a paused procedure resumes."""
        engine = self.open(_held("manual"), "manual")
        self.assertEqual(self.play(engine, "mark", "start")["outcome"]["id"], "waiting")
        engine.table.reload()
        self.assertIsNone(_turns(engine))
        answer = next(row["id"] for row in engine.table.panel("pc")["actions"]
                      if row["id"].startswith("answer-"))
        self.play(engine, answer, "hold")
        self.assertEqual(_turns(engine), 2)
        self.assertTrue(self.play(engine, answer, "hold")["duplicate"])
        self.assertEqual(_turns(engine), 2)
        self.assertEqual(_ids(engine), ["start", "hold"])
        self.assertEqual(self.replays(engine), {"ok": True, "divergences": []})

    def test_a_refused_command_keeps_its_id_when_the_table_changes(self):
        """R2. The same id returns the stored refusal after the campaign changes."""
        engine = self.open(_light_book(), "refused")
        light = lambda: engine.table.value("pc", "light")
        self.assertIn("Insufficient Light", self.refused(engine, "spend", "try"))
        self.play(engine, "gain", "gain")
        self.assertEqual(light(), 1)
        self.assertIn("Insufficient Light", self.refused(engine, "spend", "try"))
        engine.table.reload()
        self.assertIn("Insufficient Light", self.refused(engine, "spend", "try"))
        self.assertEqual(light(), 1)
        self.assertIn("already stored a different payload", self.refused(engine, "mark", "try"))
        self.assertEqual(light(), 1)
        self.play(engine, "spend", "again")
        self.assertEqual(light(), 0)
        self.assertEqual(_ids(engine), ["try", "gain", "again"])
        self.assertEqual([row["status"] for row in _log(engine)], ["refused", "completed", "completed"])

    def test_play_answer_cancel_and_end_turn_each_return_one_receipt(self):
        """R2. play, answer, cancel, and end_turn each return one receipt with schema, digest, and id."""
        manual = self.open(_held("manual"), "receipt-manual")
        judged = self.open(_held("adjudicated"), "receipt-answer")
        self.play(manual, "mark", "play-1")
        self.play(manual, "cancel", "cancel-1")
        self.play(manual, "end-turn", "turn-1")
        self.play(judged, "mark", "play-2")
        self.answer(judged, "Approve", "answer-1")
        rows = [*_log(manual), *_log(judged)]
        self.assertEqual([(row["receipt"]["command"], row["receipt"]["id"]) for row in rows], [
            ("play", "play-1"), ("cancel", "cancel-1"), ("end_turn", "turn-1"),
            ("play", "play-2"), ("answer", "answer-1")])
        for row in rows:
            self.assertEqual(row["receipt"]["schema"], 1)
            self.assertEqual(row["receipt"]["digest"], row["digest"])
            self.assertTrue(row["digest"])

    def test_the_first_screen_comes_from_the_pinned_rules(self):
        """R4. The executor is recorded before the first seat projection, which comes from Rust."""
        book = _held("adjudicated")
        book["tracks"] = [{"id": "tide", "label": "Tide", "initial": 1, "max": 4}]
        engine = self.open(book, "first-screen")
        # The save names the rules before anyone has a screen.
        self.assertEqual(engine.table.campaign["document"], call("lower", book))
        panel = engine.table.panel("pc")
        blocked = {row["id"]: row["blocked"] for row in panel["actions"]}
        self.assertEqual(blocked, {"mark": "", "spend": "Insufficient Light", "end-turn": ""})
        light, = panel["resources"]
        self.assertEqual((light["id"], light["current"], light["maximum"]), ("light", 0, 2))
        tide, = panel["tracks"]
        self.assertEqual((tide["kind"], tide["current"], tide["maximum"]), ("clock", 1, 4))
        self.play(engine, "mark", "mark")
        asked = self.asked(engine)
        self.assertEqual((asked["allowed"], asked["actor"]), (["Approve"], "pc"))
        self.assertTrue(asked["decision"])

    def test_the_gm_answer_keeps_its_id_across_a_restart(self):
        engine = self.open(_held("adjudicated"), "gm-answer")
        self.play(engine, "mark", "mark")
        decision = self.asked(engine)["decision"]
        self.answer(engine, "Approve", "gm-1", decision)
        self.assertEqual(_turns(engine), 2)
        engine.table.reload()
        self.answer(engine, "Approve", "gm-1", decision)
        self.assertEqual(_turns(engine), 2)
        self.assertEqual(_ids(engine), ["mark", "gm-1"])

    def test_a_stale_gm_answer_settles_no_later_question(self):
        engine = self.open(_held("adjudicated"), "stale-answer")
        self.play(engine, "mark", "mark-1")
        first = self.asked(engine)["decision"]
        self.answer(engine, "Approve", "gm-1", first)
        self.play(engine, "mark", "mark-2")
        self.assertNotEqual(self.asked(engine)["decision"], first)
        before = engine.campaign.state_signature()
        self.assertIn("no longer open", self.refused_answer(engine, "Approve", "gm-2", first))
        self.assertEqual(engine.campaign.state_signature(), before)

    def test_a_gm_word_and_a_gm_number_are_refused(self):
        engine = self.open(_held("adjudicated"), "gm-word")
        self.play(engine, "mark", "mark")
        asked = self.asked(engine)["decision"]
        self.assertIn("Approve the action", self.refused_answer(engine, "nope", "gm-word"))
        self.assertEqual(self.asked(engine)["decision"], asked)
        self.assertIsNone(_turns(engine))
        numbered = self.open(_number_book(), "gm-number")
        self.play(numbered, "ask", "ask")
        for value, command in ((9, "gm-high"), (True, "gm-bool")):
            self.assertIn("requested range", self.refused_answer(numbered, value, command))
        self.assertEqual(numbered.table.clock("clues", "pc"), 0)
        self.answer(numbered, 4, "gm-ok")
        numbered.table.reload()
        self.assertEqual(numbered.table.clock("clues", "pc"), 4)
        self.assertTrue(self.replays(numbered)["ok"])

    # --- a save that fails, and playing the same commands again

    def test_replay_keeps_the_roller_stream_and_refuses_a_stale_ticket_again(self):
        """R5. Replay of the supported lifecycle passes in Rust alone. Rust builds the fingerprint and returns the verdict. A rolled-back save is not a replay step, a stale decision ticket is rejected again, and the saved roller stream stays intact."""
        cast = _die_book()["procedures"][0]
        book = _held("adjudicated")
        book["procedures"].append(cast)
        # The table throws its own dice here, so what they show comes from its saved stream.
        engine, other = self.open(book, "stream", faces=None), self.open(book, "stream", faces=None)
        face = lambda table: table.table.session["tape"][0]["faces"]
        self.play(other, "cast", "cast-1")
        first = face(other)
        self.play(other, "cast", "cast-2")
        second = face(other)

        with _no_room_for(engine, "rolled"):
            before = engine.campaign.state_signature()
            self.assertIn("no space", self.refused(engine, "cast", "rolled"))
            self.assertEqual(engine.campaign.state_signature(), before)
        self.assertEqual(_log(engine), [])
        self.assertEqual(engine.campaign.state_signature(), before)
        self.play(engine, "cast", "cast-1")
        self.assertEqual(face(engine), first)
        self.play(engine, "mark", "mark")
        self.assertIn("no longer open", self.refused_answer(engine, "Approve", "stale", "d-gone.1"))
        self.assertIsNone(_turns(engine))
        self.answer(engine, "Approve", "fresh")
        self.assertEqual(_turns(engine), 2)
        engine.table.reload()
        self.play(engine, "cast", "cast-2")
        self.assertEqual(face(engine), second)
        self.assertEqual(_ids(engine), ["cast-1", "mark", "stale", "fresh", "cast-2"])
        self.assertEqual(self.replays(engine), {"ok": True, "divergences": []})
        stale = _log(engine)[2]
        self.assertEqual((stale["status"], stale["reason"]), ("refused", "That decision is no longer open"))

    def test_a_seated_id_is_stored_once_across_desks_seats_and_a_failed_save(self):
        """22. A seated id is stored once, including a refusal. The player desk and GM desk reuse it. A failed save leaves no replay entry, so the retry is the only step. A stale ticket is rejected on replay. Two seats keep their own ids across a reconnect. A command with no id is a separate submission."""
        book = _light_book()
        book["resources"][0]["max"] = 9
        book["procedures"][0]["automation_level"] = "adjudicated"
        engine = self.two(book, "seated-ids", faces=None)
        light = lambda who: engine.table.value(who, "light")
        with _no_room_for(engine, "retry"):
            self.assertIn("no space", self.refused(engine, "gain", "retry", "ada"))
            self.assertEqual(light("ada"), 0)
        self.assertEqual(_log(engine), [])
        for _ in range(2):
            self.play(engine, "gain", "retry", "ada")
            self.assertEqual(light("ada"), 1)
        for _ in range(2):
            self.assertIn("Insufficient Light", self.refused(engine, "spend", "refuse", "bo"))
        self.play(engine, "gain", "bo-gain", "bo")
        self.assertEqual((light("ada"), light("bo")), (1, 1))
        self.assertEqual(_ids(engine), ["retry", "refuse", "bo-gain"])
        self.assertEqual(_log(engine)[1]["status"], "refused")

        engine.table.reload()
        self.play(engine, "gain", "retry", "ada")
        self.play(engine, "gain", "bo-gain", "bo")
        self.assertIn("Insufficient Light", self.refused(engine, "spend", "refuse", "bo"))
        self.assertEqual((light("ada"), light("bo")), (1, 1))

        self.play(engine, "mark", "mark", "ada")
        asked = self.asked(engine)["decision"]
        self.assertIn("no longer open", self.refused_answer(engine, "Approve", "stale", "d-gone.1"))
        for _ in range(2):
            self.answer(engine, "Approve", "approve", asked)
        self.assertEqual(_turns(engine), 2)
        self.assertEqual(_ids(engine), ["retry", "refuse", "bo-gain", "mark", "stale", "approve"])

        for _ in range(2):
            engine.table.ask("ada", "/api/act", {"type": "kernel_action", "action": "gain"})
        self.assertEqual(light("ada"), 3)
        self.assertEqual(len(_log(engine)), 8)
        self.assertEqual(self.replays(engine), {"ok": True, "divergences": []})

    def test_seated_replay_keeps_both_players_the_gm_and_a_reload(self):
        """08. Seated replay keeps both players, the GM, and a reload, and a changed hit-point total is rejected."""
        book = _search_book(4, 1)
        book["procedures"][0]["automation_level"] = "assisted"
        follow = construct("follow", "Follow", [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
            {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
        ], available={"calc": "gte", "of": [{"ref": "resource.light"}, {"lit": 1}]})
        follow.update(player_action=True, automation_level="adjudicated")
        book["procedures"].append(follow)
        engine = self.two(book, "seated-replay", faces=None)
        self.assertEqual(self.play(engine, "search", "one", "ada")["outcome"]["id"], "waiting")
        engine.table.reload()
        proceed = next(row["id"] for row in engine.table.panel("ada")["actions"] if row["label"] == "Continue")
        self.play(engine, proceed, "two", "ada")
        engine.table.reload()
        self.assertEqual(self.play(engine, "follow", "three", "bo")["outcome"]["id"], "waiting")
        engine.table.reload()
        self.assertEqual(self.asked(engine)["actor"], "bo")
        self.answer(engine, "Approve", "four")
        engine.table.reload()
        self.assertEqual([row["request"].get("actor") for row in _log(engine)][:3], ["ada", "ada", "bo"])
        self.assertEqual((engine.table.value("ada", "light"), engine.table.value("bo", "light")), (0, 2))
        self.assertEqual(self.replays(engine), {"ok": True, "divergences": []})

        hurt = json.loads(json.dumps(engine.table.campaign))
        self.assertEqual(hurt["scenario"]["party"][0]["hp"], 10)
        hurt["scenario"]["party"][0]["hp"] = 0
        told = self.replays(engine, campaign=hurt)
        self.assertFalse(told["ok"])
        self.assertTrue(any("diverged" in row["note"] for row in told["divergences"]), told)
        spent = json.loads(json.dumps(engine.table.campaign))
        spent["session"]["values"]['["ada", "clue"]'] = 9
        self.assertFalse(self.replays(engine, campaign=spent)["ok"])

    def test_a_logged_turn_replays_after_a_condition_expires(self):
        """P0-A. A failed turn log leaves the condition in place, and the logged turn replays."""
        book = _book()
        book["procedures"][0]["steps"][0]["duration"] = {"turns": 1}
        engine = self.open(book, "turn-replay")
        self.play(engine, "mark", "mark")
        with _no_room_for(engine, "turn"):
            self.assertIn("no space", self.refused(engine, "end-turn", "turn"))
            self.assertEqual(engine.table.session["conditions"][0]["id"], "frightened")
            self.assertEqual(_ids(engine), ["mark"])
        self.assertEqual(engine.table.session["conditions"][0]["id"], "frightened")
        self.play(engine, "end-turn", "turn")
        self.assertEqual(engine.table.session["conditions"], [])
        self.assertEqual(_ids(engine), ["mark", "turn"])
        self.assertEqual(_log(engine)[1]["command"], "end_turn")
        self.assertTrue(self.replays(engine)["ok"])

    def test_a_campaign_outlives_the_book_it_began_from(self):
        """P0-B and 03. Replay keeps the saved campaign after the authoring profile is gone."""
        engine = self.open(_book(), "pinned-book")
        self.play(engine, "mark", "mark")
        kept, held = engine.procedure_doc, engine.table.book[0]
        rewritten = json.loads(held.read_text(encoding="utf-8"))
        rewritten["procedures"]["procedures"] = [
            row for row in rewritten["procedures"]["procedures"] if row["id"] == "spend"]
        held.write_text(json.dumps(rewritten), encoding="utf-8")
        for gone in (False, True):
            with self.subTest(gone=gone):
                if gone:
                    held.unlink()
                engine.table.reload()
                self.assertEqual(engine.procedure_doc, kept)
                self.assertEqual(_turns(engine), 2)
                self.assertEqual(engine.offers("pc")["mark"], "")
        self.play(engine, "mark", "again")
        self.assertEqual(_ids(engine), ["mark", "again"])
        self.assertTrue(self.replays(engine)["ok"])

    # --- what a book's actions may do

    def test_a_resource_input_refilled_after_a_spend_is_still_the_same_request(self):
        engine = self.open(_reading_light_book(), "read-light")
        for again in (False, True):
            told = self.play(engine, "spend", "spend-1")
            self.assertEqual(told.get("duplicate", False), again)
            self.assertEqual(engine.table.value("pc", "light"), 1)
        self.assertIn("already stored a different payload", self.refused(engine, "mark", "spend-1"))
        self.assertEqual(engine.table.value("pc", "light"), 1)

    def test_an_action_on_yourself_cannot_be_aimed_at_someone_else(self):
        engine = self.two(_book(), "aimed")
        self.assertIn("targets yourself", self.refused(engine, "mark", "mark", "ada", target="bo"))
        engine.table.reload()
        self.assertIsNone(_turns(engine))

    def test_an_unbound_number_is_refused_before_it_can_spend(self):
        book = _book()
        book["procedures"][0].update(inputs=[{"name": "stake", "type": "number"}],
                                     cost=[{"resource": "light", "amount": 1}])
        book["resources"][0]["initial"] = 1
        engine = self.open(book, "unbound-stake")
        self.assertEqual(engine.offers("pc")["mark"], "Bind the input stake in Studio")
        for _ in range(2):
            self.assertEqual(self.refused(engine, "mark", "stake-1"), "Bind the input stake in Studio")
            engine.table.reload()
        self.assertIsNone(_turns(engine))
        self.assertEqual(engine.table.value("pc", "light"), 1)
        self.assertEqual(_ids(engine), ["stake-1"])

    def test_a_helper_result_advances_the_callers_track(self):
        engine = self.open(_nested_book(), "nested")
        self.play(engine, "ask")
        self.assertEqual(engine.table.clock("clues", "pc"), 2)

    def test_a_drawn_card_grants_the_action_that_follows_it(self):
        engine = self.open(_card_book(), "cards")
        self.assertTrue(engine.offers("pc")["use"])
        self.play(engine, "draw")
        self.assertEqual(engine.table.session["zones"]["hand"], ["lantern"])
        self.play(engine, "use")

    def _laid_out(self, document, name, **layout):
        """A table whose book says what is on each screen."""
        held = systems.save_profile

        def save(book):
            return held({**book, "layout": {"gm": {"scene": ["actions", "advance"]}, "player": layout}})

        with patch.object(systems, "save_profile", save):
            return self.open(document, name)

    def test_a_shelved_actions_control_is_not_offered_and_changes_nothing(self):
        """The saved player screen decides whether player procedures are offered."""
        engine = self._laid_out(_book(), "shelved", play=["scene"], off=["actions", "authored_actions"])
        for _ in range(2):
            self.assertEqual(list(engine.offers("pc")), ["end-turn"])
            self.assertIn("Put Actions on the player screen", self.refused(engine, "mark"))
            engine.table.reload()
        self.assertIsNone(_turns(engine))
        engine = self._laid_out(_book(), "shown", play=["actions", "authored_actions"], off=[])
        self.assertIn("mark", engine.offers("pc"))
        self.play(engine, "mark", "mark")
        self.assertEqual(_turns(engine), 2)
        layout = engine.table.ask("pc", "/api/state")["system"]["layout"]
        self.assertEqual(layout["player"]["play"], ["actions", "authored_actions"])

    def test_a_saved_search_is_played_and_reloaded(self):
        """Face 3 plus Insight 1 is 4: a tie against 4 gains the clue, and 5 does not."""
        for name, target, light, clues in (("tie", 4, 1, 1), ("miss", 5, 1, 0), ("dark", 4, 0, None)):
            with self.subTest(case=name):
                engine = self.open(_search_book(target, light), "paper-" + name, faces=[3])
                value = lambda key: engine.table.value("pc", key)
                if clues is None:
                    for _ in range(2):
                        self.assertIn("Insufficient Light", self.refused(engine, "search", "s"))
                        engine.table.reload()
                    self.assertEqual((value("clue"), engine.table.session.get("tape", [])), (0, []))
                    continue
                for _ in range(2):
                    self.play(engine, "search", "s")
                    engine.table.reload()
                    self.assertEqual((value("light"), value("insight"), value("clue")), (0, 1, clues))

    def test_the_studio_report_matches_the_host_plan_and_the_seat_offers(self):
        """10. Table layouts are played as seats, and the Studio report and the host plan name the same plays."""
        source = {
            "id": "authority",
            "name": "Lamp",
            "family": "blank",
            "sheet": "written",
            "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
            "kit": {"items": {"lamp": {
                "id": "lamp", "name": "Lamp", "light": 2,
                "plays": [{
                    "name": "Shine",
                    "cost": {"resource": "light", "amount": 1},
                    "effect": {
                        "operation": "move", "target": "ally",
                        "amount": 1, "parameters": {},
                    },
                }],
            }}},
            "world": {"climates": {"fog": {"label": "Fog", "severity": 1}}},
            "procedures": {
                "version": 1,
                "revision": "compare",
                "resources": [{
                    "id": "light", "label": "Light", "min": 0, "max": 6,
                    "initial": 1, "owner": "personal",
                }],
                "procedures": [{
                    "id": "search", "label": "Search", "player_action": True,
                    "steps": [{"op": "adjust", "resource": "light", "amount": {"lit": -1}}],
                }],
            },
            "layout": {
                "player": {"play": ["actions"]},
                "gm": {"scene": ["actions"]},
            },
        }
        bundle = call("bundle", source)
        host = call("host_plan", bundle["draft"])
        self.assertTrue(bundle["ok"], bundle.get("diagnostics"))
        self.assertTrue(host["ok"], host.get("diagnostics"))
        fields = {
            (row["owner"], row["id"]): row["initial"]["number"]
            for row in bundle["draft"]["rules"]["fields"]
        }
        resources = {
            row["id"]: row["initial"]
            for row in host["plan"]["resources"]
        }
        self.assertEqual(fields[("ada", "nerve")], resources["ada.nerve"])
        self.assertEqual(fields[("lamp", "light")], resources["lamp.light"])
        self.assertEqual(fields[("fog", "severity")], resources["fog.severity"])
        self.assertEqual(resources["ada.nerve"], 2)
        self.assertEqual(resources["lamp.light"], 2)
        self.assertEqual(resources["fog.severity"], 1)
        report = sorted(row["id"] for row in bundle["actions"])
        self.assertEqual(report, ["lamp-shine", "search"])
        self.assertEqual(sorted(row["id"] for row in host["plan"]["procedures"] if row["player_action"]), report)
        self.assertNotIn("table.seat.gm", bundle["report"]["actions"])
        seats = [row["seat"] for row in call("import_checks", source)["draft"]["rules"]["actions"]]
        self.assertIn("actor.seat.player", seats)
        self.assertNotIn("table.seat.player", seats)

        engine = self._laid_out(host["plan"], "compare", play=["actions"])
        self.assertEqual(sorted(engine.offers("pc")), sorted([*report, "end-turn"]))
        guide = engine.table.ask("gm", "/api/state")["authored"]
        self.assertEqual([row["id"] for row in guide["actions"]], ["end-turn"])
        self.assertEqual(engine.table.value("pc", "actor.light"), 1)
        self.play(engine, "search", "search")
        self.assertEqual(engine.table.value("pc", "actor.light"), 0)


if __name__ == "__main__":
    unittest.main()
