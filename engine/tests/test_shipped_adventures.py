"""The shipped adventures, played through the table program with no Python behind it."""

import shutil
from contextlib import contextmanager

import pytest

from tests.test_rebuilt_ember import Player
from tests.test_rebuilt_live import ROOT, _held, table


@contextmanager
def adventure(folder, name, **swaps):
    """One shipped adventure at a fresh table, with a line of it changed where a test needs that."""
    text = (ROOT / "scenarios" / f"{name}.yaml").read_text(encoding="utf-8")
    game = next(line.split()[1] for line in text.splitlines() if line.startswith("ruleset:"))
    for old, new in swaps.get("change", ()):
        assert old in text, old
        text = text.replace(old, new)
    (folder / "scenarios").mkdir(exist_ok=True)
    for journal in (ROOT / "scenarios").glob("*_journal.yaml"):
        shutil.copy(journal, folder / "scenarios")
    with table(folder, game, text) as base:
        yield base


class Seat(Player):
    """A seat that answers what a rule asks, by the words on the button."""

    def __init__(self, base, seat):
        super().__init__(base, seat)

    def labels(self):
        return [row["label"] for row in self.state["authored"]["actions"] if not row.get("blocked")]

    def say(self, label):
        """Press the button that reads `label`."""
        for row in self.state["authored"]["actions"]:
            if row["label"] == label:
                return self.press(row["id"])
        raise AssertionError(f"{label} is not offered: {self.labels()}")

    def settle(self, *answers):
        """Answer what is asked: the first of `answers` on offer, or the first button there is."""
        for _ in range(12):
            open_ = [row for row in self.state["authored"]["actions"] if row["id"].startswith("answer-")]
            if not open_:
                return
            offered = {row["label"]: row["id"] for row in reversed(open_)}
            label = next((answer for answer in answers if answer in offered), open_[0]["label"])
            assert self.press(offered[label]) == "", (label, open_, self.state["authored"]["waiting"])

    def does(self, action, *answers, **more):
        """Press an action and settle what it asks. The dice decide the rest."""
        said = self.press(action, **more)
        self.settle(*answers)
        return said

    def take(self, feature, item):
        """Look behind something here and pick up what it hid."""
        if feature:
            assert self.send({"type": "examine", "feature": feature}) == ""
        assert self.send({"type": "take", "item": item}) == ""

    def until(self, aim, action, *answers):
        """Try an action again until its aim is met: even a big pool can miss. Returns the tries."""
        for tries in range(1, 4):
            assert self.does(action, *answers) == ""
            if self.aims()[aim] == "complete":
                return tries
        raise AssertionError(f"{action} never met {aim}")

    def tracks(self):
        return {row["id"]: row["current"] for row in self.state["authored"]["tracks"]}

    def stand_there(self, turns=80):
        """Let the foes here strike, and take it, until the game ends."""
        for _ in range(turns):
            if self.state["status"] != "active":
                return
            foe = self.offer("foe-turn") or self.offer("end-turn")
            assert self.does(foe["id"], "Take it") == ""


SURE = (("Force: 2", "Force: 9"), ("Scout: 2", "Scout: 9"), ("Strength: 3", "Strength: 9"), ("Wits: 3", "Wits: 9"))
PUSH = "Yes, roll every die that is not a 6 again"
HOPELESS = (("Force: 2", "Force: 0"), ("Strength: 3", "Strength: 0"))


def test_the_bunker_opens_and_the_stalker_is_left_outside(tmp_path):
    with adventure(tmp_path, "year_zero_smoke", change=SURE) as base:
        danna = Seat(base, "danna")
        assert not danna.offer("do-go-inside"), "nothing says there is an inside yet"
        danna.until("Open the hatch", "do-force-the-hatch", PUSH)
        assert danna.aims()["Get inside"] == "in_progress"
        assert danna.offer("do-force-the-hatch")["blocked"]
        assert not danna.offer("do-watch-the-scrub"), "that is done down in the scrub"
        assert danna.go("scrub-line") == ""
        danna.until("Spot the stalker", "do-watch-the-scrub", PUSH)
        assert danna.offer("attack-strike")["targets"]
    with adventure(tmp_path, "year_zero_smoke", change=SURE) as base:
        danna.base = base
        assert danna.go("bunker-ridge") == ""
        assert danna.does("do-go-inside") == ""
        assert danna.state["status"] == "won"


def test_noise_brings_the_stalker_up_the_ridge(tmp_path):
    with adventure(tmp_path, "year_zero_smoke", change=HOPELESS) as base:
        danna = Seat(base, "danna")
        assert not danna.offer("attack-strike")["targets"]
        for _ in range(3):
            assert danna.does("do-force-the-hatch") == ""
        assert danna.aims()["Open the hatch"] == "open"
        assert [row["name"] for row in danna.offer("attack-strike")["targets"]] == ["Zone Stalker"]
        danna.stand_there()
        assert danna.state["status"] == "lost"
        assert _held(danna.state)["hp"] == 0


def test_the_door_and_the_witness_are_handled_quietly(tmp_path):
    sure = (("Manipulation: 3", "Manipulation: 9"),)
    with adventure(tmp_path, "vampire_smoke", change=sure) as base:
        alex = Seat(base, "alex")
        will = _held(alex.state)["willpower"]
        alex.until("Open the door", "talk-talk-the-door-open", "No")
        assert not alex.offer("do-go-in"), "somebody is still watching"
        assert alex.go("fire-escape") == ""
        tries = alex.until("Handle the witness", "talk-dominate-the-witness", "No")
        assert _held(alex.state)["willpower"] == will - tries
        assert not alex.offer("talk-dominate-the-witness"), "the witness has gone"
        assert alex.go("alley") == ""
        assert alex.does("do-go-in") == ""
        assert alex.state["status"] == "won"


def test_a_broken_masquerade_brings_hunters(tmp_path):
    with adventure(tmp_path, "vampire_smoke", change=(("Strength: 3", "Strength: 0"), ("Athletics: 2", "Athletics: 0"))) as base:
        alex = Seat(base, "alex")
        for _ in range(3):
            assert not alex.offer("attack-strike")["targets"]
            assert alex.does("do-force-the-door", "No") == ""
        assert alex.aims()["Open the door"] == "open"
        assert [row["name"] for row in alex.offer("attack-strike")["targets"]] == ["Hunter Cell"]
        alex.stand_there()
        assert alex.state["status"] == "lost"


CLEVER = tuple((f"    {skill}: {value}\n", f"    {skill}: 40\n") for skill, value in (("Craft", 4), ("Investigate", 1)))
LOCK = "Lock the Canonical Frame with three Consents before prompt impact"


def test_one_agent_locks_the_canonical_frame(tmp_path):
    with adventure(tmp_path, "lattice_handshake", change=CLEVER) as base:
        me = Seat(base, "composer")
        assert me.does("talk-ask-the-membrane") == ""
        assert not me.offer("talk-ask-the-membrane"), "it says it once"
        assert me.does("talk-hear-the-trace") == ""
        assert me.does("talk-ground-the-trace", "No, let it stand") == ""
        assert me.aims()["Ground the Orphan Trace"] == "complete"
        assert _held(me.state)["free"] == 2
        assert me.go("overflow-bay") == ""
        me.take("tool-dump", "hook-diff")
        assert me.does("use-hook-diff") == ""
        assert _held(me.state)["free"] == 3
        assert not me.offer("use-hook-diff"), "it burns out"
        assert me.does("propose", "Craft", "No, let it stand") == ""
        for _ in range(3):
            assert me.does("end-turn") == ""
            assert me.does("consent", "Investigate", "No, let it stand") == ""
        assert me.state["status"] == "won"
        assert me.aims()[LOCK] == "complete"


def test_the_prompt_lands_on_an_open_frame(tmp_path):
    with adventure(tmp_path, "lattice_handshake") as base:
        me = Seat(base, "scout")
        for _ in range(6):
            assert me.does("end-turn") == ""
        assert me.state["status"] == "lost"
        assert me.aims()[LOCK] == "failed"


def test_one_relay_locks_the_beacon_frame(tmp_path):
    with adventure(tmp_path, "signal_accord") as base:
        me = Seat(base, "composer")
        assert me.does("talk-hear-the-ghost") == ""
        assert me.go("scrap-cache") == ""
        assert me.does("do-read-the-signature") == ""
        me.take("telemetry-dump", "hook-cite")
        assert me.does("use-hook-cite") == ""
        ledger = next(row for row in me.state["authored"]["zones"] if row["id"] == "ledger")
        assert "Last good bearing was 041 true before the scrub" in [card["label"] for card in ledger["cards"]]
        assert me.go("relay-core") == ""
        assert me.does("talk-name-the-ghost") == ""
        assert me.aims()["Settle what the Ghost Accord is"] == "complete"
        assert me.press("propose") == ""
        box = next(row["id"] for row in me.state["authored"]["actions"] if row.get("write"))
        assert me.press(box, text="Bearing 041 true, on the 19.2 carrier") == ""
        me.settle("Cite a fact on the Ledger", "Last good bearing was 041 true before the scrub")
        assert me.tracks()["drift"] == 0
        assert me.does("end-turn") == ""
        assert me.does("seal") == ""
        assert me.state["status"] == "won"
        assert me.aims()["Lock the Beacon Frame before blackout"] == "complete"


def test_the_signal_dies_on_an_open_frame(tmp_path):
    with adventure(tmp_path, "signal_accord") as base:
        me = Seat(base, "critic")
        for _ in range(6):
            assert me.does("end-turn") == ""
        assert me.state["status"] == "lost"
        assert me.aims()["Lock the Beacon Frame before blackout"] == "failed"


def test_silver_and_a_prayer_clear_the_way_to_the_angel(tmp_path):
    sure = (("against: 10", "against: 1"),)
    with adventure(tmp_path, "army-of-the-damned", change=sure) as base:
        me = Seat(base, "pc")
        me.take("fallen-coach", "silver-bullet")
        assert me.offer("use-silver-bullet")["blocked"], "there is no rider to fire it at yet"
        assert me.go("castle-falkenrath") == ""
        assert me.does("do-listen-at-the-gate") == ""
        assert me.go("silbern") == ""
        assert me.does("talk-ask-about-the-angel") == ""
        assert me.go("shadowgrange") == ""
        assert not [row for row in me.state["authored"]["actions"] if row["id"] == "talk-ask-for-the-fork" and not row["blocked"]]
        assert me.does("use-silver-bullet") == ""
        assert me.does("talk-ask-for-the-fork") == ""
        assert me.does("talk-tell-her-about-siegfried") == ""
        assert me.aims()["Retrieve the Tuning Fork"] == "complete"
        assert me.go("maurer-estate") == ""
        assert me.go("hall"), "the dead stand in the way"
        assert me.does("use-holy-symbol") == ""
        assert me.go("hall") == ""
        assert me.does("talk-tell-him-she-lives") == ""
        assert not me.offer("attack-strike")["targets"]
        assert me.aims()["Stop the Creation of the Undead Army"] == "complete"
        assert me.does("use-tuning-fork") == ""
        assert me.state["status"] == "won"


def test_the_first_vampire_on_the_pass_can_end_it(tmp_path):
    with adventure(tmp_path, "army-of-the-damned", change=(("hp: 10, ac: 12, to_hit: 1", "hp: 90, ac: 12, to_hit: 30"),)) as base:
        me = Seat(base, "pc")
        assert me.offer("attack-strike")["targets"]
        for _ in range(40):
            if me.state["status"] == "active":
                me.does("attack-strike", target=me.offer("attack-strike")["targets"][0]["id"])
        assert me.state["status"] == "lost"


def _sharp(*skills):
    """The detective, very good at a few things, so the dice cannot hide the way through."""
    return tuple((f"    {name}: {was}\n    ", f"    {name}: 99\n    ") for name, was in skills)


def test_the_house_is_cleared_with_its_own_dagger(tmp_path):
    sure = _sharp(("Fighting (Brawl)", 30), ("Library Use", 15)) + (("DEX: 60", "DEX: 99"), ("hp: 9\n", "hp: 1\n"))
    with adventure(tmp_path, "the_haunting", change=sure) as base:
        me = Seat(base, "pc")
        assert me.does("talk-ask-knott") == ""
        assert me.go("central-library") == ""
        for _ in range(4):
            if me.aims()["Research the house's history"] != "complete":
                assert me.does("do-search-the-library", "Leave it there") == ""
        assert me.aims()["Research the house's history"] == "complete"
        for place in ("knott-office", "the-neighborhood", "corbitt-house", "house-ground"):
            assert me.go(place) == ""
        me.take("cupboard", "corbitt-diaries")
        assert me.does("use-corbitt-diaries") == ""
        assert me.go("house-upper") == ""
        for _ in range(4):
            if not me.offer("use-corbitts-dagger"):
                assert me.does("do-catch-the-dagger", "Leave it there") == ""
        assert me.offer("use-corbitts-dagger")["blocked"], "he is not here"
        assert me.go("house-ground") == ""
        assert me.go("house-basement") == ""
        assert not me.offer("attack-strike")["targets"], "nothing stirs until the wall is opened"
        assert me.does("do-open-the-wall") == ""
        for _ in range(30):
            rats = me.offer("attack-strike")["targets"]
            if not rats:
                break
            if me.offer("attack-strike")["blocked"]:
                me.does((me.offer("foe-turn") or me.offer("end-turn"))["id"], "Dodge")
            else:
                me.does("attack-strike", "Fighting (Brawl)", target=rats[0]["id"])
        assert me.does("do-crawl-into-the-dark") == ""
        assert [row["name"] for row in me.offer("attack-strike")["targets"]] == ["Walter Corbitt, Undead Fiend"]
        for _ in range(10):
            if me.aims()["Dispose of Walter Corbitt"] == "complete":
                break
            if me.offer("use-corbitts-dagger")["blocked"]:
                me.does((me.offer("foe-turn") or me.offer("end-turn"))["id"], "Dodge")
            else:
                me.does("use-corbitts-dagger", "Leave it there")
        assert me.aims()["Dispose of Walter Corbitt"] == "complete"
        for place in ("house-ground", "corbitt-house", "the-neighborhood", "knott-office"):
            assert me.go(place) == ""
        assert me.does("talk-report-to-knott") == ""
        assert me.state["status"] == "won"


# Every face shows every symbol, he is good at all of it, and the plague is slow.
FACE = "    - {Brawn: 1, Finesse: 1, Vision: 1, Insight: 1}\n"
GIFTED = (*((f"    - {face}\n", FACE) for face in ("Brawn: 1", "Finesse: 1", "Vision: 1", "Insight: 1", "null")),
          *((f"    {name}: {was}\n", f"    {name}: 30\n") for name, was in (("Brawn", 4), ("Finesse", 2), ("Vision", 2), ("Insight", 2))),
          ("  hp: 15\n  id: pc", "  hp: 400\n  id: pc"), ("  sanity: 10\n  traits", "  sanity: 90\n  traits"),
          *((f"to_hit: {by}", "to_hit: -19") for by in (0, 1, 2)))


class Mayhew(Seat):
    """Charles, who rolls his dice for a pool and spends what they show."""

    def __init__(self, base):
        super().__init__(base, "pc")

    def round(self):
        """End the turn, take what comes, and roll the round."""
        for _ in range(12):
            foe = self.offer("foe-turn")
            if not foe:
                break
            assert self.does("foe-turn", "Take it") == ""
        if self.state["status"] != "active":
            return
        assert self.does("end-turn") == ""
        if self.offer("round") and not self.offer("round")["blocked"]:
            assert self.does("round", "No more") == ""

    def until(self, action, done, turns=40):
        """Roll rounds until `action` has done what it is for."""
        for _ in range(turns):
            if done():
                return
            row = self.offer(action)
            if row and not row["blocked"]:
                self.does(action, "No more")
            else:
                self.round()
        raise AssertionError(f"{action} never came off")

    def fight(self, attack, turns=60):
        for _ in range(turns):
            row = self.offer(attack)
            if not row or not row["targets"]:
                return
            if row["blocked"]:
                self.round()
            else:
                self.does(attack, target=row["targets"][0]["id"])
        raise AssertionError("the fight never ended")

    def has(self, item):
        return any(row["item"] == item for row in self.state["authored"]["journey"]["items"])

    def knows(self, words):
        return words in str(self.state["facts"])

    def walk(self, *places):
        for place in places:
            assert self.go(place) == "", place


def test_the_bell_is_silenced_and_charles_walks_out(tmp_path):
    with adventure(tmp_path, "nightmare_dicebound", change=GIFTED) as base:
        me = Mayhew(base)
        assert me.does("round") == ""
        assert me.does("talk-question-the-skiffman") == ""
        assert not me.offer("talk-take-the-knife"), "he has not refused yet"
        me.until("talk-ask-for-the-knife", lambda: me.has("knife") or me.offer("talk-take-the-knife"))
        assert me.does("talk-send-him-away") == ""
        assert not me.offer("talk-send-him-away"), "the skiff has gone"
        assert me.has("knife")
        me.until("do-open-the-crate", lambda: me.has("crowbar"))
        me.until("do-open-the-barrel", lambda: me.has("harbour-chart"))
        me.take("rubbish-bin", "lodging-receipt") if me.go("the-causeway") == "" else None
        assert me.does("use-lodging-receipt") == ""
        assert me.knows("Room 3")
        me.until("do-break-the-kiosk-door", lambda: me.knows("stands open"))
        me.walk("the-kiosk")
        me.until("do-crack-the-safe", lambda: me.has("chapel-gate-key"))
        me.walk("the-causeway", "the-town-square")
        assert me.does("equip-knife") == ""
        me.fight("attack-quick-slash")
        assert me.does("talk-hear-quilp") == ""
        me.walk("the-side-street", "the-warehouse")
        me.until("do-break-the-red-seal", lambda: me.has("red-seal-scrap"))
        me.take("watchman-desk", "jamerson-page-3")
        assert me.does("use-jamerson-page-3") == ""
        me.walk("the-side-street", "the-inn", "the-inn-room")
        me.take("desk", "jamerson-notes")
        me.until("use-jamerson-notes", lambda: me.aims().get("Decipher Jamerson's Messages") == "complete")
        assert me.aims()["Find Jamerson's Lodgings"] == "complete"
        me.walk("the-inn", "the-kitchen", "the-basement")
        assert me.go("the-smugglers-tunnels"), "the door is still a wall"
        me.until("do-feel-along-the-bricks", lambda: me.knows("hidden door in the larder"))
        me.walk("the-smugglers-tunnels")
        me.fight("attack-quick-slash")
        me.take("dock-grate", "jamersons-journal")
        assert me.does("use-jamersons-journal") == ""
        assert me.aims()["Find Jamerson's Fate"] == "complete"
        me.walk("the-crypt")
        assert me.does("do-study-the-shrine") == ""
        assert me.go("the-old-ones-chamber"), "it wants the seal"
        me.walk("minster-abbey")
        me.take("altar", "jamerson-page-8")
        assert me.does("use-jamerson-page-8") == ""
        assert me.aims()["Uncover Evidence"] == "complete"
        me.take("cassock-chest", "preacher-seal")
        me.walk("the-town-square")
        points = _held(me.state)["face_points"]
        assert me.does("talk-pay-quilp") == ""
        assert _held(me.state)["face_points"] == points + 3
        me.walk("minster-abbey", "the-crypt", "the-old-ones-chamber")
        assert me.does("do-break-the-circle") == ""
        me.walk("the-crypt", "minster-abbey", "the-town-square")
        me.until("do-look-for-the-crack", lambda: me.knows("hairline crack"))
        me.fight("attack-hard-stab")
        assert me.aims()["Silence the Bell"] == "complete"
        assert me.has("escape-key")
        me.walk("the-fish-market", "the-back-alley", "the-garden", "the-forest")
        assert me.does("do-leave-minster") == ""
        assert me.aims()["Escape Minster"] == "complete"
        assert me.state["status"] == "won"


def test_the_dock_does_not_wait(tmp_path):
    with adventure(tmp_path, "nightmare_dicebound", change=(("  hp: 15\n  id: pc", "  hp: 2\n  id: pc"),)) as base:
        me = Mayhew(base)
        assert me.does("round") == ""
        assert me.offer("talk-send-him-away")
        for _ in range(3):
            assert not me.offer("attack-fist-brawn")["targets"]
            me.round()
        assert not me.offer("talk-send-him-away"), "he cast off by himself"
        me.round()
        assert me.state["authored"]["journey"]["climate"]["label"] == "Red fog"
        me.round()
        assert [row["name"] for row in me.offer("attack-fist-brawn")["targets"]] == ["Red Townsman"]
        for _ in range(60):
            if me.state["status"] == "active":
                me.round()
        assert me.state["status"] == "lost"


@pytest.mark.parametrize("way", ["slip past", "fight"])
def test_the_corridor_has_two_ways_to_the_door(tmp_path, way):
    with adventure(tmp_path, "fixtures/tiny_minimal", change=(("hp: 6\n    max_hp: 6", "hp: 60\n    max_hp: 60"),)) as base:
        mira = Seat(base, "mira")
        for _ in range(80):
            if mira.state["status"] != "active":
                break
            press = "do-slip-past" if way == "slip past" else "attack-strike"
            offer = mira.offer(press)
            if offer.get("blocked"):
                foe = mira.offer("foe-turn")
                assert mira.does(foe["id"] if foe and not foe.get("blocked") else "end-turn") == ""
            else:
                assert mira.does(press, **({"target": offer["targets"][0]["id"]} if way == "fight" else {})) == ""
        assert mira.state["status"] == "won"
        assert mira.aims()["Reach the door"] == "complete"
