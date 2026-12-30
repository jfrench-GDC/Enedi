"""The Rust table as the tests play it.

Each table is one campaign in the program ``core/examples/test_table.rs``. A
seat plays through the same desk that a browser uses, so a test here sees what a
player sees and is refused as a player is refused.
"""

import atexit
import json
import os
import shutil
import subprocess
import tempfile
from copy import deepcopy
from pathlib import Path

ENGINE = Path(__file__).resolve().parents[1]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ENGINE.parent / "core" / "target"))
PROGRAM = TARGET / "debug" / "examples" / ("test_table" + (".exe" if os.name == "nt" else ""))
# After the named dice, a table throws tens, held to the size of the die.
AFTER = [10] * 200


class Refused(Exception):
    """The table said no, in the words the player reads."""

    def __init__(self, message, said=None):
        super().__init__(message)
        self.said = said


def build():
    """The program as the checkout now writes it. Cargo does nothing when it is up to date."""
    if shutil.which("cargo"):
        subprocess.run(["cargo", "build", "--locked", "--quiet", "--example", "test_table",
                        "--manifest-path", str(ENGINE.parent / "core" / "Cargo.toml")], check=True)
    return str(PROGRAM)


class Program:
    """The running program. One serves a whole test process."""

    running = None

    def __init__(self):
        self.proc = subprocess.Popen([build()], stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, text=True, encoding="utf-8")
        self.pid = os.getpid()
        atexit.register(self.stop)

    def stop(self):
        if self.pid == os.getpid():
            self.proc.stdin.close()
            self.proc.wait(timeout=20)

    @classmethod
    def ask(cls, **body):
        if cls.running is None or cls.running.pid != os.getpid():
            cls.running = cls()
        proc = cls.running.proc
        proc.stdin.write(json.dumps(body) + "\n")
        proc.stdin.flush()
        line = proc.stdout.readline()
        if not line:
            cls.running = None
            raise AssertionError(f"the table program stopped at {body.get('op')}")
        reply = json.loads(line)
        if "error" in reply:
            raise Refused(reply["error"])
        return reply["ok"]


def call(name, *args):
    """A question to the rules that needs no table."""
    return Program.ask(op="call", name=name, args=list(args))


class Sheet:
    """One person at the table: their card, and where the journey has them."""

    def __init__(self, table, name):
        self.table, self.id = table, name

    @property
    def data(self):
        scenario = self.table.campaign["scenario"]
        rows = [*(scenario.get("party") or []), *(scenario.get("npcs") or [])]
        for fight in scenario.get("encounters") or []:
            rows += fight.get("enemies") or []
        return next(row for row in rows if row["id"] == self.id)


class Dice:
    """The dice a test sets out, thrown in order at whichever roll comes next."""

    def __init__(self, table):
        self.table = table

    @property
    def queue(self):
        left = ((self.table.campaign.get("session") or {}).get("force") or {}).get("*") or []
        return left[:max(0, len(left) - len(AFTER))]

    @queue.setter
    def queue(self, faces):
        self.table.flush()
        self.table.tell(op="dice", faces=[*faces, *AFTER])


class Table:
    """One campaign of a saved book, played by its seats."""

    opened = 0

    def __init__(self, folder, scene, *, rolls=None, seed=7, name=None):
        Table.opened += 1
        self.name = f"table-{Table.opened}"
        self.key = name or f"{scene['id']}-table"
        self.folder, self.scene, self.seed, self.rolls = Path(folder), scene, seed, rolls
        self.scenario = self.folder / "scenarios" / f"{self.name}.yaml"
        self.scenario.parent.mkdir(exist_ok=True)
        self.scenario.write_text(json.dumps(scene), encoding="utf-8")
        self.db = self.folder / f"{self.name}.sqlite"
        self.count, self.steps, self.seen, self.kept, self.seated = 0, [], None, None, set()
        # Told of the session after each accepted press.
        self.on_act, self.commands = None, set()
        held = self.folder / "rulesets" / f"{scene.get('ruleset')}.json"
        self.book = (held, held.read_text(encoding="utf-8")) if held.is_file() else None
        self.dice = Dice(self)
        self.open()
        if rolls is not None:
            self.dice.queue = rolls

    def open(self):
        self.forget()
        Program.ask(op="open", table=self.name, scenario=str(self.scenario),
                    campaign=self.key, db=str(self.db), seed=self.seed)

    def tell(self, **body):
        """One request, remembered so that ``replay`` can repeat it."""
        self.forget()
        self.steps.append(deepcopy(body))
        return Program.ask(table=self.name, **body)

    def forget(self):
        self.seen = self.kept = None

    @property
    def campaign(self):
        """The saved campaign. What a test changes in it is laid out before the next request."""
        if self.seen is None:
            self.seen = Program.ask(op="campaign", table=self.name)
            self.kept = deepcopy(self.seen)
        return self.seen

    @property
    def game(self):
        """The campaign without what only a test, or the log of refused commands, put there."""
        campaign = deepcopy(self.campaign)
        session = campaign.get("session") or {}
        for aside in ("force", "command_log"):
            session.pop(aside, None)
        if not session:
            campaign.pop("session", None)
        return campaign

    @property
    def session(self):
        return self.campaign.get("session") or {}

    def flush(self):
        if self.seen is not None and self.seen != self.kept:
            self.tell(op="keep", campaign=self.seen)

    def reload(self):
        """Close the table and open it again from its file."""
        self.flush()
        self.open()
        return self

    def close(self):
        Program.ask(op="close", table=self.name)

    def ask(self, who, path, body=None):
        """A request from one seat's browser, or from the GM's."""
        self.flush()
        if who != "gm" and who not in self.seated:
            self.seated.add(who)
            self.tell(op="ask", who=who, path="/api/seats/claim", body={"seat": who})
        send = Program.ask if body is None else self.tell
        more = {"table": self.name} if body is None else {}
        reply = send(op="ask", who=who, path=path, body=body, **more)
        if reply["status"] != 200:
            raise Refused(reply["body"].get("error") or str(reply["body"]), reply)
        return reply["body"]

    def sheet(self, actor):
        return Sheet(self, actor).data

    def panel(self, actor):
        return self.ask(actor, "/api/state")["authored"]

    def offer(self, actor, action):
        return next((row for row in self.panel(actor)["actions"] if row["id"] == action), None)

    def value(self, actor, resource):
        return next(row["current"] for row in self.panel(actor)["resources"] if row["id"] == resource)

    def clock(self, track="tide", actor="ada"):
        return next(row["current"] for row in self.panel(actor)["tracks"] if row["id"] == track)

    def act(self, actor, action, **more):
        self.ask(actor, "/api/act", {"type": "kernel_action", "action": action, **more})
        command = more.get("command_id")
        if self.on_act and (command is None or command not in self.commands):
            self.on_act(self.session)
        self.commands.add(command)
        return self.told(action)

    def told(self, action):
        """What the last press came to."""
        session = self.session
        if session.get("pause"):
            return {"outcome": {"id": "waiting"}, "outputs": {}}
        outputs = (session.get("projection") or [{}])[-1].get("outputs") or {}
        won = outputs.get("success")
        ended = "resolved" if not isinstance(won, bool) else "success" if won else "failure"
        says = [row["payload"]["text"] for row in session.get("events") or [] if row.get("id") == "say"]
        return {"outputs": outputs, "outcome": {"id": "turn" if action == "end-turn" else ended},
                **({"says": says} if says else {})}

    def play(self, actor, action, *answers, target=None, command_id=None):
        """Press an action, then answer each question it asks by the label on the button."""
        self.count += 1
        more = {"target": target} if target else {}
        result = self.act(actor, action, command_id=command_id or f"c{self.count}", **more)
        for answer in answers:
            offered = self.panel(actor)["actions"]
            row = next((row for row in offered if row["label"] == answer or row.get("write")), None)
            if row is None:
                raise AssertionError(f"{answer!r} is not among {[row['label'] for row in offered]}")
            self.count += 1
            said = {"text": answer} if row.get("write") else {}
            result = self.act(actor, row["id"], command_id=f"c{self.count}", **said)
        return result

    def end_turn(self):
        return self.play("ada", "end-turn")

    def replay(self):
        """The campaign that the same requests make at a fresh table."""
        self.flush()
        if self.book:
            # A later table of the test may have changed the book on the shelf.
            self.book[0].write_text(self.book[1], encoding="utf-8")
        again = Table(self.folder, self.scene, seed=self.seed, name=self.key)
        for step in self.steps:
            if step["op"] == "keep":
                step = {**step, "campaign": {**step["campaign"]}}
            again.tell(**step)
        return again.campaign


def save_book(folder, book, *, inside=False):
    """Save a rulebook as Studio does, with the World and Kit pages its journeys read.

    The shelf is the folder's ``rulesets``, or the folder itself when ``inside``."""
    book = deepcopy(book)
    rules = book.get("procedures")
    if isinstance(rules, dict) and rules.get("journeys") is not None:
        kit = book.get("kit") or {}
        book["procedures"] = call("gather", rules, book.get("world") or {}, kit)
    faults = (call("problems", book["procedures"]) or call("diagnose", book["procedures"])) if rules else []
    if (book.get("creation") or {}).get("sections"):
        faults += [{**row, "message": f"{row['path']}: {row['message']}"}
                   for row in call("creation", "faults", book["creation"])]
    if faults:
        raise Refused(faults[0]["message"], faults)
    shelf = Path(folder) if inside else Path(folder) / "rulesets"
    shelf.mkdir(exist_ok=True)
    held = shelf / f"{book['id']}.json"
    body = {"id": book["id"], "text": json.dumps(book)}
    if held.is_file():
        body["revision"] = call("revision", held.read_text(encoding="utf-8"))
    call("save_rules", str(shelf), body)
    return book


_SHELF = []


def shelf():
    """The folder that the books of the running test are saved in."""
    return _SHELF[-1]


def use_shelf(folder):
    """Save books in ``folder``, until the returned call puts the last one back."""
    _SHELF.append(str(folder))
    return _SHELF.pop


def cast(game):
    """The ready-made characters that Studio offers for this game."""
    shelf = Path(__file__).resolve().parents[2] / "studio" / "catalog" / "starting_rules.json"
    return json.loads(shelf.read_text(encoding="utf-8"))["shipped"].get(game, [])
