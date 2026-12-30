"""Ember Hollow rebuilt as data, on the real table program with no Python."""

from tests.test_rebuilt_live import ROOT, Desk, _held, table

ADVENTURE = (ROOT / "scenarios" / "ember_hollow.yaml").read_text(encoding="utf-8")


class Player(Desk):
    """One character, played by pressing what the desk offers."""

    count = 0

    def __init__(self, base, seat="pc"):
        super().__init__(base, "guesttok")
        self.seat = seat
        self.ask("/api/seats/claim", {"seat": seat})
        self.state = self.ask("/api/character/choose", {"mode": "written"})[1]

    def send(self, body):
        self.count += 1
        status, reply = self.ask("/api/act", {**body, "command_id": f"{self.seat}-{self.count}"})
        if status != 200:
            return reply["error"]
        self.state = reply
        return ""

    def press(self, action, **more):
        return self.send({"type": "kernel_action", "action": action, **more})

    def go(self, place):
        return self.send({"type": "move", "location": place})

    def look(self):
        self.state = self.ask("/api/state")[1]
        return self.state

    def offer(self, action):
        rows = {row["id"]: row for row in self.state["authored"]["actions"]}
        return rows.get(action)

    def aims(self):
        return {row["name"]: row["status"] for row in self.state["objectives"]}

    def carried(self):
        return [row["item"] for row in self.state["authored"]["journey"].get("items", [])]


def test_the_cold_ends_without_a_fight(tmp_path):
    with table(tmp_path, "ember-lite", ADVENTURE) as base:
        vessa = Player(base)
        assert vessa.state["pc"]["name"] == "Vessa"
        numbers = {row["id"]: row["current"] for row in vessa.state["authored"]["resources"]}
        assert (numbers["wis"], numbers["to-hit"], numbers["hp"]) == (3, 2, 12)
        assert vessa.offer("talk-ask-for-a-stone")["blocked"]
        assert vessa.press("talk-ask-maren") == ""
        assert vessa.press("talk-ask-maren"), "she says it once"
        assert vessa.go("the-cottage") == ""
        assert vessa.press("talk-ask-wren") == ""
        assert vessa.aims()["Learn why the fires died"] == "complete"
        assert vessa.go("the-square") == ""
        assert vessa.press("talk-ask-for-a-stone") == ""
        assert "warm-stone" in vessa.carried()
        assert vessa.go("the-bridge") == ""
        assert vessa.go("the-hollow") == "Halven bars the way across."
        assert vessa.offer("use-warm-stone")["blocked"], "it is for the Hollow"
        assert vessa.offer("attack-strike")["targets"]
        assert vessa.press("talk-offer-the-ring") == ""
        assert "ring" not in vessa.carried()
        assert "ring" not in [row["id"] for row in vessa.state["pc"]["inventory"]]
        assert vessa.offer("attack-strike")["blocked"], "he has stood down"
        assert vessa.aims()["Reach the Hollow"] == "complete"

    # The table closes at the bridge. The way is still open when it opens again.
    with table(tmp_path, "ember-lite", ADVENTURE) as base:
        vessa.base = base
        assert vessa.go("the-hollow") == ""
        assert vessa.press("use-warm-stone") == ""
        assert vessa.aims() == dict.fromkeys(vessa.aims(), "complete")
        assert vessa.state["status"] == "won"
        assert vessa.press("test") == "This game is over."


def test_the_hearth_charm_heals_once(tmp_path):
    hurt = ADVENTURE.replace("    hp: 12\n    max_hp", "    hp: 4\n    max_hp")
    with table(tmp_path, "ember-lite", hurt) as base:
        vessa = Player(base)
        assert vessa.press("use-hearth-charm") == ""
        assert _held(vessa.state)["hp"] == 7
        assert "hearth-charm" not in vessa.carried()
        assert vessa.press("use-hearth-charm")


def _fight(vessa, foe):
    for _ in range(60):
        if vessa.press("attack-strike", target=foe):
            return


def test_a_fight_opens_the_bridge_and_ends_the_cold(tmp_path):
    strong = ADVENTURE.replace("to_hit: 2\n    damage: 1d6+2", "to_hit: 9\n    damage: 1d6+9").replace("hp: 12", "hp: 200")
    with table(tmp_path, "ember-lite", strong) as base:
        vessa = Player(base)
        vessa.go("the-bridge")
        _fight(vessa, "enemy-Guard Halven")
        assert vessa.aims()["Reach the Hollow"] == "complete"
        assert vessa.go("the-hollow") == ""
        _fight(vessa, "enemy-Ashward")
        assert vessa.state["status"] == "won"
        assert vessa.aims()["End the cold"] == "complete"


def test_the_game_is_lost_when_nobody_is_left_standing(tmp_path):
    frail = (ADVENTURE.replace("to_hit: 2\n    damage: 1d6+2", "to_hit: 9\n    damage: 1").replace("hp: 12", "hp: 2")
             .replace("to_hit: 1\n", "to_hit: 30\n"))
    with table(tmp_path, "ember-lite", frail) as base:
        vessa = Player(base)
        vessa.go("the-bridge")
        _fight(vessa, "enemy-Guard Halven")
        assert _held(vessa.state)["hp"] == 0
        assert vessa.state["status"] == "lost"
