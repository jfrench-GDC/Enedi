"""What a GM changes by hand at a shipped game, over HTTP, with no Python behind the table."""

from contextlib import contextmanager

import pytest

from tests.test_rebuilt_live import Desk, _held
from tests.test_shipped_adventures import GIFTED, Mayhew, Seat, adventure


class Gm(Desk):
    def __init__(self, base):
        super().__init__(base, "hosttok")
        self.told = 0

    def world(self):
        status, world = self.ask("/api/gm/world")
        assert status == 200, world
        return world

    def row(self, kind, id_):
        return next(row for row in self.world()[kind] if row["id"] == id_)

    def does(self, op, **more):
        """Use one power. Returns why it was refused, or nothing."""
        self.told += 1
        body = {"op": op, "command_id": f"gm-{self.told}", **more}
        status, state = self.ask("/api/gm/act", body)
        assert status in (200, 400), state
        return "" if status == 200 else state["error"]


@contextmanager
def _ember(folder):
    with adventure(folder, "ember_hollow") as base:
        yield base, Gm(base), Seat(base, "pc")


def test_the_desk_lists_everyone_with_the_books_own_numbers(tmp_path):
    with _ember(tmp_path) as (_, gm, vessa):
        world = gm.world()
        assert world["here"] == "the-square"
        party = world["party"][0]
        assert (party["name"], party["hp"], party["max_hp"], party["alive"]) == ("Vessa", 12, 12, True)
        assert {row["id"] for row in party["inventory"]} == {"ring", "hearth-charm"}
        assert {"id": "wis", "label": "Wisdom", "current": 3} in party["numbers"]
        ashward = next(foe for foe in world["enemies"] if foe["name"] == "Ashward")
        assert (ashward["hp"], ashward["location"], ashward["alive"]) == (10, "the-hollow", True)
        assert ashward["id"] in next(row for row in world["encounters"] if row["id"] == "the-guardian")["enemies"]
        assert ashward["id"] in next(row for row in world["locations"] if row["id"] == "the-hollow")["enemies"]
        assert {row["name"] for row in world["bestiary"]} == {"Guard Halven", "Ashward"}
        assert next(row for row in world["items"] if row["id"] == "ring")["holder"] == "pc"
        for private in ("enemies", "bestiary", "party", "encounters"):
            assert "numbers" not in str(vessa.state.get(private))


def test_a_character_is_hurt_and_healed_within_what_the_sheet_allows(tmp_path):
    with _ember(tmp_path) as (base, gm, vessa):
        assert gm.does("damage", target="pc", amount=5) == ""
        assert gm.row("party", "pc")["hp"] == 7
        assert _held(vessa.look())["hp"] == 7
        assert gm.does("heal", target="pc", amount=99) == ""
        assert gm.row("party", "pc")["hp"] == 12
        assert "already" in gm.does("heal", target="pc", amount=1)
        assert gm.does("number", target="pc", resource="wis", by=1) == ""
        assert _held(vessa.look())["wis"] == 4
        assert gm.does("number", target="pc", resource="luck", by=1) == "They have no such number."
        assert "above nothing" in gm.does("damage", target="pc", amount=-3)
        # The same command again is the same change, and a player has no such power.
        again = {"op": "damage", "target": "pc", "amount": 2, "command_id": "once"}
        assert [gm.ask("/api/gm/act", again)[0] for _ in range(2)] == [200, 200]
        assert gm.row("party", "pc")["hp"] == 10
        for path in ("/api/gm/act", "/api/act"):
            assert vessa.ask(path, {"op": "heal", "target": "pc", "amount": 1, "command_id": path})[0] in (400, 403)
        assert gm.row("party", "pc")["hp"] == 10


def test_a_foe_falls_by_the_books_rules_and_can_stand_again(tmp_path):
    with _ember(tmp_path) as (base, gm, vessa):
        assert gm.does("teleport", location="the-bridge") == ""
        halven = next(foe["id"] for foe in gm.world()["enemies"] if foe["name"] == "Guard Halven")
        vessa.look()
        assert vessa.offer("attack-strike")["targets"][0]["id"] == halven
        assert gm.does("damage", target=halven, amount=14) == ""
        assert gm.row("enemies", halven)["alive"] is False
        assert gm.row("encounters", "bridge-guard")["state"] == "defeated"
        vessa.look()
        assert not vessa.offer("attack-strike") or not vessa.offer("attack-strike")["targets"]
        assert gm.does("revive", target=halven) == ""
        assert any(token["id"] == halven for token in gm.world()["battles"]["the-bridge"]["tokens"])
        assert (gm.row("enemies", halven)["hp"], gm.row("enemies", halven)["alive"]) == (14, True)
        vessa.look()
        assert vessa.offer("attack-strike")["targets"]


def test_foes_and_people_are_placed_moved_and_taken_out(tmp_path):
    with _ember(tmp_path) as (base, gm, vessa):
        ashward = next(foe["id"] for foe in gm.world()["enemies"] if foe["name"] == "Ashward")
        assert gm.does("spawn", copy=ashward, count=2, location="the-square") == ""
        new = [foe for foe in gm.world()["enemies"] if foe["location"] == "the-square"]
        assert [foe["name"] for foe in new] == ["Ashward 2", "Ashward 3"]
        vessa.look()
        assert [row["name"] for row in vessa.offer("attack-strike")["targets"]] == ["Ashward 2", "Ashward 3"]
        assert gm.does("damage", target=new[0]["id"], amount=4) == ""
        # It keeps its wound when it is moved, and nobody else shares it.
        assert gm.does("place", target=new[0]["id"], location="the-bridge") == ""
        assert [gm.row("enemies", foe["id"])["hp"] for foe in new] == [6, 10]
        assert gm.row("enemies", new[0]["id"])["location"] == "the-bridge"
        assert gm.does("remove", target=new[1]["id"]) == ""
        assert new[1]["id"] not in [foe["id"] for foe in gm.world()["enemies"]]
        assert gm.does("place", target="maren", location="the-square") == ""
        assert gm.row("npcs", "maren")["location"] == "the-square"
        assert gm.does("add_npc", name="A pedlar") == ""
        assert gm.row("npcs", "a-pedlar")["location"] == "the-square"
        assert gm.does("start_fight", encounter="the-guardian") == ""
        assert gm.row("enemies", ashward)["location"] == "the-square"
        assert "no such place" in gm.does("place", target="maren", location="nowhere")
        assert "together" in gm.does("place", target="pc", location="the-bridge")


def test_things_change_hands_and_a_reload_keeps_it_all(tmp_path):
    with _ember(tmp_path) as (base, gm, vessa):
        assert gm.does("take_away", **{"from": "pc", "item": "hearth-charm"}) == ""
        assert [row["id"] for row in gm.row("party", "pc")["inventory"]] == ["ring"]
        vessa.look()
        assert not vessa.offer("use-hearth-charm")
        assert "not carrying" in gm.does("take_away", **{"from": "pc", "item": "hearth-charm"})
        assert gm.does("give", to="pc", item="hearth-charm") == ""
        assert "already" in gm.does("give", to="pc", item="hearth-charm")
        assert gm.does("damage", target="pc", amount=1) == ""
    with adventure(tmp_path, "ember_hollow") as base:
        gm.base = vessa.base = base
        pc = gm.row("party", "pc")
        assert pc["hp"] == 11 and {row["id"] for row in pc["inventory"]} == {"ring", "hearth-charm"}
        vessa.look()
        assert vessa.offer("use-hearth-charm")


def test_conditions_are_the_books_own(tmp_path):
    with adventure(tmp_path, "the_haunting") as base:
        gm = Gm(base)
        named = gm.world()["conditions"][0]
        assert gm.does("condition", target="pc", add=named["label"]) == ""
        assert gm.row("party", "pc")["conditions"] == [named["label"]]
        assert gm.does("condition", target="pc", remove=named["label"]) == ""
        assert gm.row("party", "pc")["conditions"] == []
        assert named["label"] in gm.does("condition", target="pc", add="on a boat")


def test_nobody_talks_or_studies_with_a_foe_on_them(tmp_path):
    held = ("talk-question-the-skiffman", "talk-ask-for-the-knife", "talk-send-him-away", "do-read-the-wax")
    with adventure(tmp_path, "nightmare_dicebound", change=GIFTED) as base:
        gm, me = Gm(base), Mayhew(base)
        assert me.does("round") == ""
        assert [me.offer(id_)["blocked"] for id_ in held] == [""] * 4
        assert gm.does("start_fight", encounter="red-procession") == ""
        me.look()
        assert [me.offer(id_)["blocked"] for id_ in held] == ["Not while a foe is on you"] * 4
        assert "Not while a foe is on you" in me.press("talk-send-him-away")
        assert me.offer("talk-send-him-away"), "he is still here"
        me.fight("attack-fist-brawn")
        assert [me.offer(id_)["blocked"] for id_ in held[2:]] == [""] * 2
        assert me.does("talk-send-him-away") == ""
        assert not me.offer("talk-send-him-away")


def test_clocks_and_climates_are_the_books_own(tmp_path):
    with adventure(tmp_path, "nightmare_dicebound") as base:
        gm = Gm(base)
        world = gm.world()
        clock = world["clocks"][0]
        assert gm.does("clock", owner=clock["owner"], clock=clock["id"], amount=1) == ""
        assert gm.row("clocks", clock["id"])["current"] == clock["current"] + 1
        assert gm.does("clock_reset", owner=clock["owner"], clock=clock["id"]) == ""
        assert gm.row("clocks", clock["id"])["current"] == clock["current"]
        other = next(row["id"] for row in world["climates"] if row["id"] != "lit")
        assert gm.does("environment", location="the-dock", environment=other) == ""
        assert gm.row("locations", "the-dock")["environment"] == other
        assert "no such climate" in gm.does("environment", location="the-dock", environment="soup")


@pytest.mark.parametrize("name", ["the_haunting", "vampire_smoke", "lattice_handshake", "army-of-the-damned",
                                  "signal_accord", "year_zero_smoke"])
def test_every_adventure_gives_the_gm_its_party_and_foes(name, tmp_path):
    with adventure(tmp_path, name) as base:
        gm = Gm(base)
        world = gm.world()
        assert world["party"] and all(row["numbers"] for row in world["party"]), world["party"]
        for foe in world["enemies"]:
            assert foe["hp"] is not None and foe["hp"] > 0 and foe["alive"], foe
        for who in [*world["party"][:1], *world["enemies"][:1]]:
            if who["hp"]:
                kind = "party" if who in world["party"] else "enemies"
                assert gm.does("damage", target=who["id"], amount=1) == "", who
                assert gm.row(kind, who["id"])["hp"] == who["hp"] - 1
