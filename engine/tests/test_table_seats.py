"""Seats, invites and roles at the table host, as browsers meet them."""

import tempfile
import unittest
from pathlib import Path

from tests.native_table import GUEST_TOKEN, HOST_TOKEN, WRITTEN, Desk, written_table

GM_ONLY = "Open the GM desk (/gm) to change this party table."


class HostCase(unittest.TestCase):
    options: dict = {}

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.table = written_table(self.folder, **self.options)
        self.addCleanup(self.table.stop)

    def mark(self, desk, command, **more):
        return desk.post("/api/act", {"type": "play", "procedure": "mark", "command_id": command, **more})


class Seats(HostCase):
    def test_the_party_fills_the_seats_and_one_browser_holds_each(self):
        first, second = self.table.player(), self.table.player()
        self.assertEqual([(row["id"], row["open"]) for row in first.get("/api/seats")[1]["seats"]],
                         [("alpha", True), ("beta", True), ("gamma", True)])
        status, claimed = first.post("/api/seats/claim", {"seat": "alpha"})
        self.assertEqual((status, claimed["pc"]["id"], claimed["seated"]), (200, "alpha", True))
        for resume in ({}, {"resume": True}):
            status, refused = second.post("/api/seats/claim", {"seat": "alpha", **resume})
            self.assertEqual((status, refused["error"]), (400, "that seat is already claimed"))
        self.assertEqual(second.post("/api/seats/claim", {"seat": "beta"})[1]["pc"]["id"], "beta")
        # The browser that holds a seat may ask for it again.
        self.assertEqual(first.post("/api/seats/claim", {"seat": "alpha"})[0], 200)
        self.assertEqual([row["open"] for row in second.get("/api/seats")[1]["seats"]], [False, False, True])

    def test_a_player_without_a_seat_sees_the_lobby_and_cannot_act(self):
        player = self.table.player()
        lobby = player.get("/api/state")[1]
        self.assertFalse(lobby["seated"])
        self.assertNotIn("party_sheets", lobby)
        self.assertEqual(lobby["pc"]["id"], "")
        self.assertEqual({key for row in lobby["party"] for key in row}, {"id", "name", "open", "filled", "label"})
        status, refused = self.mark(player, "one")
        self.assertEqual((status, refused["error"]), (400, "this connection may only act as the seat it claimed"))

    def test_an_action_belongs_to_the_seat_and_not_to_the_name_in_it(self):
        player = self.table.player("alpha")
        self.table.player("beta")
        self.assertEqual(self.mark(player, "one", actor="beta")[0], 400)
        self.assertEqual(self.mark(player, "two")[0], 200)
        # What only a GM may do is refused as an action.
        self.assertEqual(player.post("/api/act", {"type": "damage", "target": "beta", "amount": 1})[0], 400)

    def test_one_browser_can_open_the_gms_desk_after_a_players(self):
        """The GM's desk is asked what waits for the GM, also where a player sat before."""
        self.table.stop()
        folder = self.folder / "vow"
        folder.mkdir()
        table = written_table(folder, WRITTEN.replace("  player_action: true\n", (
            "  player_action: true\n  automation_level: adjudicated\n")))
        self.addCleanup(table.stop)
        browser = table.player("alpha")
        self.assertEqual(self.mark(browser, "one")[0], 200)
        self.assertEqual(browser.raw("GET", f"/gm?k={HOST_TOKEN}")[0], 200)
        asked = browser.get("/api/gm/world")[1]["procedure_prompt"]
        self.assertEqual((asked["actor"], asked["allowed"]), ("alpha", ["Approve"]))
        answer = {"op": "procedure_answer", "decision": asked["decision"], "value": "Approve", "command_id": "yes"}
        self.assertEqual(browser.post("/api/gm/act", answer)[0], 200)
        # And the player's link in the same browser is the player's desk again.
        self.assertEqual(browser.raw("GET", f"/join?k={GUEST_TOKEN}")[0], 200)
        self.assertEqual(browser.get("/api/state")[1]["seat"], "alpha")
        self.assertEqual(browser.get("/api/gm/world")[0], 403)

    def test_what_a_player_types_stays_words(self):
        gm, player = self.table.gm(), self.table.player("alpha")
        before = gm.get("/api/state")[1]["party_sheets"]
        self.assertEqual(player.post("/api/turn", {"text": "@damage beta 1"})[0], 200)
        said = gm.post("/api/turn", {"text": "The room darkens.", "as": "gm"})[1]["transcript"]
        self.assertEqual([(row["role"], row["text"]) for row in said],
                         [("player", "@damage beta 1"), ("gm", "The room darkens.")])
        self.assertEqual(gm.get("/api/state")[1]["party_sheets"], before)

    def test_only_the_gm_or_its_own_player_frees_a_seat(self):
        gm, player, other = self.table.gm(), self.table.player("gamma"), self.table.player("beta")
        self.assertEqual(other.post("/api/seats/release", {"seat": "gamma"})[0], 403)
        status, freed = gm.post("/api/seats/release", {"seat": "gamma"})
        self.assertEqual((status, freed["seats"][2]["open"]), (200, True))
        self.assertFalse(player.get("/api/state")[1]["seated"])
        self.assertEqual(other.post("/api/seats/release", {"seat": "beta"})[0], 200)
        self.assertFalse(other.get("/api/state")[1]["seated"])

    def test_a_change_reaches_the_other_desks(self):
        gm, player, other = self.table.gm(), self.table.player("alpha"), self.table.player("beta")
        self.assertEqual(player.post("/api/turn", {"text": "I knock."})[0], 200)
        for desk in (gm, other):
            self.assertEqual(desk.get("/api/state")[1]["transcript"][-1]["text"], "I knock.")


class Roles(HostCase):
    def test_a_guest_reaches_nothing_that_belongs_to_the_gm(self):
        for guest in (self.table.player(), self.table.player("alpha")):
            # A cookie may ask for the GM's page. The token decides the role.
            asked = {"Cookie": f"dm_token={GUEST_TOKEN}; dm_gm=1"}
            for path in ("/gm", "/edit", "/app", "/rules", "/studio",
                         "/api/scenario", "/api/library", "/api/gm/world"):
                with self.subTest(path=path):
                    self.assertEqual(guest.raw("GET", path)[0], 403)
                    self.assertEqual(Desk(self.table.port, "none").raw("GET", path, **asked)[0], 403)
            for path, body in (("/api/reset", {}), ("/api/launch", {"file": "room.yaml", "fresh": True}),
                               ("/api/invite/rotate", {}), ("/api/scenario", {"document": {}, "revision": "x"}),
                               ("/api/seats/release", {"seat": "beta"}), ("/api/audio", {}), ("/api/portraits", {}),
                               ("/api/gm/act", {"op": "narrate", "text": "Mine."})):
                with self.subTest(path=path):
                    status, refused = guest.post(path, body)
                    self.assertEqual(status, 403, refused)
                    self.assertTrue(refused["error"])
        self.assertEqual(self.table.player().post("/api/reset")[1]["error"], GM_ONLY)

    def test_the_invite_holds_the_guest_token_alone(self):
        for desk in (self.table.gm(), self.table.player()):
            invite = desk.get("/api/seats")[1]["join_url"]
            self.assertTrue(invite.endswith(f"/join?k={GUEST_TOKEN}"), invite)
            self.assertNotIn(HOST_TOKEN, invite)

    def test_a_wrong_token_opens_no_desk(self):
        stranger = Desk(self.table.port, "wrong")
        self.assertEqual(stranger.opened, 403)
        for path in ("/api/state", "/api/seats", "/api/stream"):
            status, _, body = stranger.raw("GET", path)
            self.assertEqual(status, 403)
            self.assertNotIn(b"Alpha", body)


class Links(HostCase):
    options = {"extra": ("--public-url", "https://table.example")}

    def test_a_public_address_is_the_one_players_are_sent(self):
        self.assertEqual(self.table.gm().get("/api/seats")[1]["join_url"],
                         f"https://table.example/join?k={GUEST_TOKEN}")


class Solo(unittest.TestCase):
    def test_one_player_alone_is_seated_by_their_link(self):
        with tempfile.TemporaryDirectory() as folder:
            alone = WRITTEN.replace("- {id: beta, name: Beta, hp: 2, max_hp: 2}\n", "").replace(
                "- {id: gamma, name: Gamma, hp: 2, max_hp: 2}\n", "")
            table = written_table(Path(folder), alone)
            try:
                state = Desk(table.port, HOST_TOKEN).get("/api/state")[1]
                self.assertEqual([row["id"] for row in state["party"]], ["alpha"])
                self.assertEqual([row["open"] for row in state["party"]], [True])
            finally:
                table.stop()

    def test_the_two_tokens_must_differ(self):
        with tempfile.TemporaryDirectory() as folder, self.assertRaises(AssertionError):
            written_table(Path(folder), host="same", guest="same")


if __name__ == "__main__":
    unittest.main()
