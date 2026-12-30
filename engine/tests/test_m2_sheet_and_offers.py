"""What an authored book reads from a character's sheet, and whom a seat may act on.

Every table here is an original published book with two seats and Python gameplay off.
"""

import json

import pytest

from tests.host import EngineError, call, execute_action, seat
from tests._m2_projects import (
    action, adjust, book, calc, published, ref, refused_publication, resource, roll, seed_for, total,
)


def party(ada, bo=None):
    return [{"id": "ada", "name": "Ada", "hp": 10, "fields": ada},
            {"id": "bo", "name": "Bo", "hp": 10, "fields": bo if bo is not None else {}}]


def breath_book(name, field="lung", key="breath", **binding):
    """Diving needs breath. The balance is fed by one named sheet field."""
    dive = action("dive", [adjust("depth", 1)], cost=[{"resource": key, "amount": 2}])
    return book(name, [dive], resources=[
        resource(key, 3, sheet={"field": field}, **binding),
        resource("depth", 0),
    ])


# --- one-time reads

@pytest.mark.parametrize("value,offered", [(0, False), (1, False), (2, True), (9, True)])
def test_a_sheet_number_decides_the_offer_and_zero_is_a_number(value, offered):
    with published(breath_book("breath"), party=party({"lung": value}, {"lung": 9})) as table:
        assert table.balance("breath") == value
        assert ("dive" in table.offers()) is offered
        assert "dive" in table.offers("bo"), "one seat's sheet reached the other"
        if not offered:
            table.refuse("dive")


def test_a_paid_balance_is_never_filled_again_from_the_sheet():
    with published(breath_book("spent"), party=party({"lung": 4})) as table:
        table.play("dive")
        assert (table.balance("breath"), table.balance("depth")) == (2, 1)
        table.engine.campaign.entities["ada"].data["fields"]["lung"] = 9
        assert table.balance("breath") == 2
        table.play("dive")
        assert table.balance("breath") == 0
        table.refuse("dive")
        table.reload()
        assert table.balance("breath") == 0


def test_a_missing_number_keeps_the_start_unless_the_book_requires_it():
    with published(breath_book("optional", missing="optional"), party=party({"Lung ": 9})) as table:
        assert table.balance("breath") == 3
    with published(breath_book("required", missing="required"), party=party({"lung": 5}, {})) as table:
        assert table.balance("breath") == 5
        assert "no number for lung" in table.blocked("dive", "bo")
        assert "no number for lung" in table.refuse("dive", "bo")
        # The seat that did fill the sheet plays on.
        table.play("dive")
        assert table.balance("breath") == 3


@pytest.mark.parametrize("value,words", [
    (12, "outside bounds"), (-1, "outside bounds"), ("many", "whole number"), (1.5, "whole number"),
    (True, "whole number"),
])
def test_a_number_the_book_cannot_hold_is_refused_and_changes_nothing(value, words):
    with published(breath_book("bounds"), party=party({"lung": 4}, {"lung": 4})) as table:
        table.engine.campaign.entities["ada"].data["fields"]["lung"] = value
        # The page still opens, and the greyed-out action says what is wrong.
        assert words in table.blocked("dive")
        assert words in table.refuse("dive")
        table.play("dive", "bo")
        assert table.balance("breath", "bo") == 2


def test_renaming_the_balance_and_the_field_changes_nothing_a_player_sees():
    shown = []
    for name, field, key in (("plain", "lung", "breath"), ("renamed", "kelp", "quartz")):
        with published(breath_book(name, field, key), party=party(
            {field: 5, key: 1, "depth": 8}, {field: 2},
        )) as table:
            table.play("dive")
            shown.append([table.balance(key), table.balance("depth"), table.balance(key, "bo"),
                          sorted(table.offers()), sorted(table.offers("bo"))])
            # A field that merely shares a balance's name is not a source for it.
            assert table.balance("depth") == 1
            table.proof()
    assert shown[0] == shown[1]


# --- live reads

def reach_book(name, **extra):
    """Reach is read from the sheet each time. It sets how far a throw goes."""
    throw = action("throw", [roll("die"), adjust("shore", calc("add", total("die"), ref("resource.reach")))])
    return book(name, [throw, *extra.pop("actions", [])], resources=[
        resource("reach", 1, sheet={"field": "arm"}, read="execution"),
        resource("shore", 0, 99),
    ], **extra)


def test_a_live_number_follows_the_sheet_and_a_repeat_keeps_the_old_answer():
    with published(reach_book("live"), seed=seed_for(3, 3), party=party({"arm": 2}, {"arm": 7})) as table:
        table.play("throw")
        assert table.balance("shore") == 5
        table.engine.campaign.entities["ada"].data["fields"]["arm"] = 6
        assert table.balance("reach") == 6
        assert table.balance("shore") == 5, "a finished throw moved with the sheet"
        table.play("throw")
        assert table.balance("shore") == 14
        spec, first = table.sent[0]
        assert execute_action(dict(spec), table.engine)["duplicate"] is True
        assert table.balance("shore") == 14


def test_a_live_number_can_be_spent_only_inside_one_action():
    """Studio rehearsal reads the sheet again before each action, and so does the table."""
    lean = action("lean", [adjust("shore", ref("resource.reach"))],
                  cost=[{"resource": "reach", "amount": 2}])
    with published(reach_book("paid", actions=[lean]), party=party({"arm": 3})) as table:
        for landed in (1, 2):
            table.play("lean")
            assert table.balance("shore") == landed, "the cost was not taken before the step"
            assert table.balance("reach") == 3
        table.engine.campaign.entities["ada"].data["fields"]["arm"] = 1
        table.refuse("lean")


def test_a_number_kept_on_the_sheet_is_read_and_written_there():
    """The author's own field, spent by an action and changed at the table in between."""
    dive = action("dive", [adjust("depth", 1)], cost=[{"resource": "breath", "amount": 2}])
    authored = book("kept", [dive], resources=[
        resource("breath", 3, sheet={"field": "lung"}, read="linked"), resource("depth", 0)])
    with published(authored, party=party({"lung": 6, "other": 1}, {})) as table:
        people = table.engine.campaign.entities
        table.play("dive")
        assert people["ada"].data["fields"] == {"lung": 4, "other": 1}
        people["ada"].data["fields"]["lung"] = 3
        assert table.balance("breath") == 3
        table.play("dive")
        table.refuse("dive")
        assert people["ada"].data["fields"]["lung"] == 1
        # A sheet without the number starts from the book's, and keeps what is left.
        assert people["bo"].data.get("fields", {}) == {}
        table.play("dive", "bo")
        assert people["bo"].data["fields"] == {"lung": 1}
        table.reload()
        assert (table.balance("breath"), table.balance("breath", "bo")) == (1, 1)


def test_a_number_worked_out_from_others_cannot_be_kept_on_the_sheet():
    reasons = refused_publication(book("derived", [action("wait", [adjust("aim", 1)])], resources=[
        resource("aim", 0, sheet={"modifier": "STR"}, read="linked")]))
    assert any("worked out from others" in reason for reason in reasons), reasons


# --- whom a seat may act on

def crew_book(name, *, other_write=True, **parts):
    """Ada spends her own rope to lift another seat, whose reply waits on them."""
    haul = action("haul", [roll("die"), adjust("height", total("die"), target="other")],
                  target="other_actor", cost=[{"resource": "rope", "amount": 1}], **parts)
    return book(name, [haul], resources=[
        resource("rope", 2), resource("height", 0, 9, other_write=other_write),
        resource("secret", 4, visibility="gm"),
    ])


def test_the_payer_and_the_target_are_never_confused():
    with published(crew_book("crew"), seed=seed_for(6, 2)) as table:
        assert "haul" in table.offers()
        table.play("haul", target="bo")
        assert (table.balance("rope"), table.balance("rope", "bo")) == (1, 2)
        assert (table.balance("height"), table.balance("height", "bo")) == (0, 6)
        table.play("haul", target="bo")
        # Ada's rope is gone. Bo never paid, so Bo may still haul.
        assert "haul" not in table.offers()
        table.refuse("haul", target="bo")
        assert "haul" in table.offers("bo")
        table.proof()


@pytest.mark.parametrize("target", [None, "ada", "nobody", "chest"])
def test_an_unavailable_target_draws_and_spends_nothing(target):
    with published(crew_book("refused"), seed=seed_for(2)) as table:
        table.refuse("haul", **({"target": target} if target else {}))
        assert table.balance("rope") == 2


def test_a_dead_or_departed_target_stops_being_offered():
    fallen = crew_book("fallen")
    fallen["procedures"]["resources"].append(resource("health", 9, sheet={"entry": "hp"}))
    with published(fallen) as table:
        assert "haul" in table.offers()
        table.engine.campaign.entities["bo"].data["hp"] = 0
        assert "haul" not in table.offers()
        table.refuse("haul", target="bo")


def test_a_refusal_never_tells_one_seat_what_the_other_hides():
    peek = action("peek", [adjust("height", 1)], available=calc("gt", ref("resource.secret"), 5))
    with published(book("quiet", [peek], resources=[
        resource("height", 0), resource("secret", 4, visibility="gm"),
    ])) as table:
        words = json.dumps(table.view()) + table.refuse("peek")
        assert "secret" not in words.lower()


def test_a_reason_never_names_a_number_only_the_gm_sees():
    """Too little of it, or a sheet that lacks it, greys the action out without saying which."""
    pay = action("pay", [adjust("height", 1)], cost=[{"resource": "omen", "amount": 5}])
    read = action("read", [adjust("height", ref("resource.omen"))])
    hidden = resource("omen", 4, visibility="gm", label="Buried crown",
                      sheet={"field": "crown"}, missing="required")
    with published(book("hush", [pay, read], resources=[resource("height", 0), hidden]),
                   party=party({"crown": 4}, {})) as table:
        assert table.blocked("pay") == "Requirement not met"
        assert "read" in table.offers()
        assert table.blocked("read", "bo") == "The GM needs to finish your character sheet"
        for seat in ("ada", "bo"):
            words = (json.dumps(table.view(seat)) + table.refuse("pay", seat)).lower()
            assert not any(name in words for name in ("omen", "crown")), words


def test_an_effect_on_everyone_changes_a_shared_number_once():
    steps = [{**adjust(name, 2), "target": "party"} for name in ("shared-pot", "own-pot")]
    steps += [{"op": "advance", "track": name, "amount": {"lit": 1}, "target": "party"}
              for name in ("shared-clock", "own-clock")]
    tracks = [{"id": f"{owner}-clock", "label": owner, "min": 0, "max": 9, "initial": 0,
               "owner": kind} for owner, kind in (("shared", "shared"), ("own", "personal"))]
    with published(book("tide", [action("rise", steps)], tracks=tracks, resources=[
        resource("shared-pot", 0, 9, owner="shared"), resource("own-pot", 0, 9),
    ])) as table:
        table.play("rise")
        for seat in ("ada", "bo"):
            shown = {row["id"]: row["current"]
                     for part in ("resources", "tracks") for row in table.view(seat)[part]}
            assert shown == {"shared-pot": 2, "own-pot": 2, "shared-clock": 1, "own-clock": 1}
        table.proof()


@pytest.mark.parametrize("bad,words", [
    ({**roll("die"), "visibility": "owner"}, "private step"),
    ({**roll("die"), "instrument": "flat"}, "weight of at least 1"),
    ({"op": "reroll", "roll": "fair", "count": 1}, "Name the die"),
])
def test_an_action_no_player_could_use_is_refused_before_publication(bad, words):
    """Also when a helper does it. The GM's own procedures may still roll in private."""
    flat = [{"id": "flat", "faces": [{"value": {"number": 1}, "weight": 0}]}]
    steps = [roll("fair"), adjust("height", total("fair")), bad]
    if bad["op"] == "roll":
        steps.append(adjust("height", total("die")))
    helper = {**action("helper", steps), "player_action": False}
    call = action("call", [{"op": "call", "procedure": "helper", "inputs": {}}])
    kept = [resource("height", 0, 99)]
    for rows in ([action("open", steps)], [call, helper]):
        reasons = refused_publication(book("dud", rows, resources=kept, instruments=flat))
        assert any(words in reason for reason in reasons), reasons
    wait = action("wait", [adjust("height", 1)])
    with published(book("fine", [wait, helper], resources=kept, instruments=flat)) as table:
        assert "wait" in table.offers()


def test_a_requirement_cannot_read_a_seat_that_is_not_chosen_yet():
    """The offer is drawn before the target is picked, so this could never be played."""
    reasons = refused_publication(crew_book(
        "guess", available=calc("lt", ref("aim.resource.height"), 6)))
    assert any("another seat's number" in reason for reason in reasons), reasons


def test_a_book_cannot_reach_a_balance_its_owner_did_not_open():
    assert refused_publication(crew_book("closed", other_write=False))


def test_only_the_asking_seat_answers_and_the_lift_lands_once():
    """Nobody else may answer Ada's question, and the lift lands once on the seat she chose."""
    ask = action("lift", [
        {"op": "choice", "as": "grip", "options": [
            {"id": "hold", "label": "Hold"}, {"id": "let", "label": "Let go"}]},
        adjust("height", 3, target="other"),
    ], target="other_actor", cost=[{"resource": "rope", "amount": 1}])
    with published(book("pause", [ask], resources=[
        resource("rope", 2), resource("height", 0, 9, other_write=True),
    ])) as table:
        table.play("lift", target="bo")
        assert table.balance("height", "bo") == 0
        table.reload()
        with pytest.raises(EngineError):
            table.play("lift", "bo", target="ada")
        table.answer("Hold")
        assert (table.balance("rope"), table.balance("height", "bo")) == (1, 3)
        table.proof()
