"""Rulebooks that the tests write from the steps any author can use."""

from tests.steps import construct, document

# The seated check adds this ability from the acting character's sheet.
CHECK_ABILITY = "WIS"
# The seated GURPS success roll reads this skill from the acting character.
CHECK_SKILL = "Guns"
# The opposed roll reads this skill from each investigator's sheet.
OPPOSED_SKILL = "Spot Hidden"
# The seated ICRPG attempt adds this stat from the acting character's sheet.
CHECK_STAT = "DEX"
# The seated FitD action roll reads this action's dots from the sheet.
CHECK_ACTION = "Prowl"
# The seated Gumshoe clue reads this investigative rating from the sheet.
CLUE_ABILITY = "Evidence Collection"
# The fact a trained investigator learns when the clue procedure grants.
CLUE_FACT = "blotter-page"
# The extra fact a clue-pool spend buys after the core clue.
CLUE_EXTRA_FACT = "blotter-extra"
# The fact an authored Amber power grants. The procedure does not read the power name.
POWER_FACT = "declared-working"
# The seated Amber rank compare reads this attribute from the sheet.
COMPARE_RANK = "Warfare"


def _band_steps(partial: int = 3) -> list:
    return [
        {"op": "set", "name": "margin", "type": "number", "value": {
            "calc": "sub", "of": [{"ref": "total"}, {"ref": "dc"}],
        }},
        {"op": "set", "name": "full", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
        {"op": "set", "name": "close", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": -int(partial)}],
        }},
        {"op": "branch", "when": {"ref": "full"}, "then": [
            {"op": "set", "name": "band", "type": "number", "value": {"lit": 2}},
        ], "else": [
            {"op": "branch", "when": {"ref": "close"}, "then": [
                {"op": "set", "name": "band", "type": "number", "value": {"lit": 1}},
            ], "else": [
                {"op": "set", "name": "band", "type": "number", "value": {"lit": 0}},
            ]},
        ]},
    ]


def look_document(dc: int, *, partial: int = 3) -> dict:
    """Look harder. The difficulty is a literal in this procedure, not a family gate."""
    look = construct(
        "look", "Look harder",
        cost=[{"resource": "vision", "amount": 1}],
        inputs=[{"name": "proficiency", "type": "number"}],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "band", "type": "number"},
        ],
        steps=[
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "input.proficiency"},
                ],
            }},
            {"op": "set", "name": "dc", "type": "number", "value": {"lit": int(dc)}},
            *_band_steps(partial),
        ],
    )
    notice = construct(
        "notice", "Notice",
        outputs=[{"name": "dc", "type": "number"}],
        steps=[
            {"op": "set", "name": "dc", "type": "number", "value": {"lit": 12}},
        ],
    )
    return document(
        [look, notice],
        revision="cp-01",
        resources=[{"id": "vision", "label": "Vision", "min": 0, "max": 9, "initial": 1, "owner": "personal"}],
    )


def study_seal_document(*, vision: int = 1, proficiency: int = 0, target: int = 12) -> dict:
    """Spend one Vision to study the wax seal.

    The die is summed, then proficiency is added, then that total is compared
    with ``value.target``. A tie marks the sigil for the acting seat and grants
    one face point. A miss still spends the Vision. The barrel is not opened,
    and Insight is not spent. A seat that already holds the sigil is not offered
    the action, so a second study does not spend.
    """
    study = construct(
        "study_seal", "Study the seal",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "resource.proficiency"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "sigil", "amount": {"lit": 1}},
                {"op": "adjust", "resource": "face_points", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "sigil", "type": "number", "value": {"ref": "resource.sigil"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "sigil", "type": "number"},
        ],
        cost=[{"resource": "vision", "amount": 1}],
        available={"calc": "eq", "of": [{"ref": "resource.sigil"}, {"lit": 0}]},
    )
    study["player_action"] = True
    return document(
        [study],
        revision="m2-study-seal",
        resources=[
            {"id": "vision", "label": "Vision", "min": 0, "max": 9,
             "initial": int(vision), "owner": "personal"},
            {"id": "proficiency", "label": "Proficiency", "min": 0, "max": 20,
             "initial": int(proficiency), "owner": "personal"},
            {"id": "sigil", "label": "Sigil", "min": 0, "max": 1, "initial": 0, "owner": "personal"},
            {"id": "face_points", "label": "Face points", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "insight", "label": "Insight", "min": 0, "max": 9, "initial": 1, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Difficulty", "type": "number", "initial": int(target),
        }],
    )


def recall_mark_document(*, insight: int = 1, sigil: int = 0) -> dict:
    """Spend one Insight to grant the dock-barrel fact once the mark is seen.

    The sigil is that mark. While it is still zero the offer is refused, Insight
    stays put, and the journal is unchanged. Once the sigil is one, this writes
    the existing passage for the acting seat and raises that seat's recalled
    flag from zero to one. A second recall is refused before it spends. The
    barrel is not opened.
    """
    recall = construct(
        "recall_mark", "Recall the mark",
        [
            {"op": "emit", "for": "scenario", "event": "learn",
             "payload": {"fact": "dock-barrel"}},
            {"op": "adjust", "resource": "recalled", "amount": {"lit": 1}},
        ],
        cost=[{"resource": "insight", "amount": 1}],
        available={"all": [
            {"calc": "eq", "of": [{"ref": "resource.sigil"}, {"lit": 1}]},
            {"calc": "eq", "of": [{"ref": "resource.recalled"}, {"lit": 0}]},
        ]},
    )
    recall["player_action"] = True
    return document(
        [recall],
        revision="m2-recall-mark",
        resources=[
            {"id": "insight", "label": "Insight", "min": 0, "max": 9,
             "initial": int(insight), "owner": "personal"},
            {"id": "sigil", "label": "Sigil", "min": 0, "max": 1,
             "initial": int(sigil), "owner": "personal"},
            {"id": "recalled", "label": "Recalled", "min": 0, "max": 1,
             "initial": 0, "owner": "personal"},
        ],
        facts=["dock-barrel"],
    )


def equip_document() -> dict:
    """Move the lantern from the pack into the hand. The delay is one round.

    The lantern is the dock's own tool. It leaves the pack and is held at once.
    The acting seat's delay rises from zero to one, so a second offer is refused
    before the card can move again. The other seat's delay stays zero.
    """
    equip = construct(
        "equip", "Equip",
        [
            {"op": "move", "card": "lantern", "from": "pack", "to": "hand"},
            {"op": "adjust", "resource": "delay", "amount": {"lit": 1}},
        ],
        available={"calc": "eq", "of": [{"ref": "resource.delay"}, {"lit": 0}]},
    )
    equip["player_action"] = True
    return document(
        [equip],
        revision="m2-equip",
        resources=[{
            "id": "delay", "label": "Delay", "min": 0, "max": 1,
            "initial": 0, "owner": "personal",
        }],
        zones=[
            {"id": "pack", "initial": ["lantern"]},
            {"id": "hand", "initial": []},
        ],
    )


def open_pool_document() -> dict:
    """Roll one die and replace this seat's pool with the face just shown.

    Face 1 is Brawn, face 2 is blank, face 3 is Finesse, and face 4 is Insight.
    A blank face leaves the pool empty. The die itself does not change, and the
    other seat's pool stays untouched. Opening an enemy blow stays on the catalog.
    """
    opened = construct("open_pool", "Open the pool", [{"op": "pool"}])
    opened["player_action"] = True
    return document(
        [opened],
        revision="m2-open-pool",
        dice=[{
            "id": "iron", "cap": 1,
            "faces": [{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}],
        }],
    )


def ability_check_document(*, target: int = 12) -> dict:
    """Roll a d20, add this seat's own sheet modifier, and compare it with the target.

    Wisdom is the modifier. A tie or a higher total marks the pass for the
    acting seat. One point under leaves that mark at zero, and it does not
    change hit points. Strength on the same sheet is not added, and neither
    is the other seat's modifier.
    """
    check = construct(
        "check", "Ability check",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "resource.modifier"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    check["player_action"] = True
    return document(
        [check],
        revision="m2-ember-check",
        resources=[
            {"id": "modifier", "label": "Modifier", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": CHECK_ABILITY}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Difficulty", "type": "number", "initial": int(target),
        }],
    )


def take10_document(*, target: int = 15) -> dict:
    """Treat the natural as 10, add this seat's own sheet modifier, and compare.

    No die is rolled. Wisdom is the modifier. A tie or a higher total marks
    the pass for the acting seat. One point under leaves that mark at zero,
    and it does not change hit points. Strength on the same sheet is not
    added, and neither is the other seat's modifier. Attack, save, take 20,
    damage, initiative, and opportunity stay on the catalog.
    """
    check = construct(
        "take10", "Take 10",
        [
            {"op": "set", "name": "natural", "type": "number", "value": {"lit": 10}},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"ref": "natural"},
                    {"ref": "resource.modifier"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    check["player_action"] = True
    return document(
        [check],
        revision="m2-d20-take10",
        resources=[
            {"id": "modifier", "label": "Modifier", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": CHECK_ABILITY}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Difficulty", "type": "number", "initial": int(target),
        }],
    )


def _advantage_steps(keep: str) -> list:
    """Two d20s, keep one, add this seat's modifier, and compare with the target.

    ``highest`` keeps the die that helps. ``lowest`` is the same roll kept the
    other way. The kept face is the sum. A tie or a higher total grants one
    mark. A miss leaves that mark where it was.
    """
    return [
        {"op": "roll", "as": "die", "count": {"lit": 2}, "sides": 20,
         "mode": "sum", "keep": keep, "keep_n": 1},
        {"op": "set", "name": "total", "type": "number", "value": {
            "calc": "add", "of": [
                {"read": "die", "reading": "sum"},
                {"ref": "resource.modifier"},
            ],
        }},
        {"op": "compare", "as": "margin", "left": {"ref": "total"},
         "right": {"ref": "value.target"}},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
        {"op": "branch", "when": {"ref": "success"}, "then": [
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
        ]},
        {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
        {"op": "commit"},
    ]


def advantage_document(*, target: int = 15) -> dict:
    """Roll two d20s, keep the higher, add this seat's modifier, and compare it with the target.

    Wisdom is the modifier. A tie or a higher total marks the pass for the
    acting seat. One point under leaves that mark at zero, and it does not
    change hit points. Strength on the same sheet is not added, and neither
    is the other seat's modifier. Disadvantage keeps the lower die instead.
    """
    outputs = [
        {"name": "total", "type": "number"},
        {"name": "success", "type": "boolean"},
        {"name": "mark", "type": "number"},
    ]
    advantage = construct("advantage", "Advantage", _advantage_steps("highest"), outputs=outputs)
    disadvantage = construct(
        "disadvantage", "Disadvantage", _advantage_steps("lowest"), outputs=outputs,
    )
    advantage["player_action"] = True
    disadvantage["player_action"] = True
    return document(
        [advantage, disadvantage],
        revision="m2-advantage",
        resources=[
            {"id": "modifier", "label": "Modifier", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": CHECK_ABILITY}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Difficulty", "type": "number", "initial": int(target),
        }],
    )


def _tiny_test_steps(need: int) -> list:
    """Two d6 faces. The highest face is the total. Meeting ``need`` marks the pass.

    Traits are fiction tags and are not read. A miss leaves the mark and hit
    points where they started. The other seat is not changed.
    """
    return [
        {"op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6, "mode": "sum"},
        {"op": "set", "name": "total", "type": "number", "value": {
            "read": "die", "reading": "highest",
        }},
        {"op": "compare", "as": "margin", "left": {"ref": "total"},
         "right": {"lit": int(need)}},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
        {"op": "branch", "when": {"ref": "success"}, "then": [
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
        ]},
        {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
        {"op": "commit"},
    ]


def tiny_test_document() -> dict:
    """Roll 2d6 and succeed when any face meets the success number.

    The highest face is the total. A face of 5 or 6 marks the pass. Focus is
    the same roll that succeeds on 4 or higher. Traits stay fiction tags and
    are not read as a rating. Advantage, disadvantage, evade, hit points, and
    the fallen state stay on the Tiny catalog.
    """
    outputs = [
        {"name": "total", "type": "number"},
        {"name": "success", "type": "boolean"},
        {"name": "mark", "type": "number"},
    ]
    test = construct("test", "Test", _tiny_test_steps(5), outputs=outputs)
    focus = construct("focus", "Focused test", _tiny_test_steps(4), outputs=outputs)
    test["player_action"] = True
    focus["player_action"] = True
    return document(
        [test, focus],
        revision="m2-tiny-test",
        resources=[
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 6, "owner": "personal"},
        ],
    )


def success_roll_document(*, skill: int = 10) -> dict:
    """Roll 3d6 and succeed at or under this seat's own Guns skill.

    The dice are summed and compared with that skill. Margin is the skill
    less the roll, so a tie or a lower total marks the pass. One point over
    leaves the mark, hit points, and fatigue where they started. A total of
    18 misses even when the skill is 18 or higher. A 17 that is still at or
    under the skill succeeds. The other seat's skill is not read. Contests,
    defense, damage after DR, fatigue spends, and character-point awards stay
    on the catalog, as do a critical on 3 or 4 when that roll is over the skill.
    """
    check = construct(
        "success", "Success roll",
        [
            {"op": "roll", "as": "die", "count": {"lit": 3}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "resource.skill"}, "lower_wins": True},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "eighteen", "type": "boolean", "value": {
                "calc": "eq", "of": [{"ref": "total"}, {"lit": 18}],
            }},
            {"op": "branch", "when": {"ref": "eighteen"}, "then": [
                {"op": "set", "name": "success", "type": "boolean",
                 "value": {"lit": False, "type": "boolean"}},
            ]},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    check["player_action"] = True
    return document(
        [check],
        revision="m2-gurps-success",
        resources=[
            {"id": "skill", "label": "Guns", "min": 0, "max": 30,
             "initial": int(skill), "owner": "personal", "sheet": {"skill": CHECK_SKILL}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
            {"id": "fp", "label": "Fatigue", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
    )


def fitd_action_document(*, rating: int = 2) -> dict:
    """Roll this seat's action dots as d6s and keep the highest.

    The pool size is that seat's own Prowl rating. ``keep: highest`` with
    ``keep_n`` 1 keeps one face as the total. A six marks the pass. A four or
    five is a partial that still succeeds and raises that seat's partial mark.
    Under four fails and leaves both marks where they started. Stress on this
    seat and every resource on the other seat stay put. Zero-dice keep-lowest,
    position and effect framing, resistance stress, push and assist costs,
    harm, and clocks stay on the FitD catalog.
    """
    action = construct(
        "action", "Action roll",
        [
            {"op": "roll", "as": "die", "count": {"ref": "resource.rating"}, "sides": 6,
             "mode": "sum", "keep": "highest", "keep_n": 1},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"lit": 4}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "full", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "total"}, {"lit": 6}],
            }},
            {"op": "branch", "when": {"ref": "full"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ], "else": [
                {"op": "branch", "when": {"ref": "success"}, "then": [
                    {"op": "adjust", "resource": "partial", "amount": {"lit": 1}},
                ]},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "partial", "type": "number", "value": {"ref": "resource.partial"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
            {"name": "partial", "type": "number"},
        ],
    )
    action["player_action"] = True
    return document(
        [action],
        revision="m2-fitd-action",
        resources=[
            {"id": "rating", "label": "Prowl", "min": 0, "max": 4,
             "initial": int(rating), "owner": "personal", "sheet": {"action": CHECK_ACTION}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "partial", "label": "Partial", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "stress", "label": "Stress", "min": 0, "max": 9,
             "initial": 0, "owner": "personal", "sheet": {"stress": True}},
        ],
    )


def fitd_zero_document(*, rating: int = 0) -> dict:
    """Roll 2d6 and keep the lowest when this seat has no action dots.

    Rating starts at zero. Two d6 faces are rolled with ``keep: lowest``
    ``keep_n`` 1, the same keep op bonus die and disadvantage reuse. A six
    marks the pass. A four or five is a partial that still succeeds and raises
    that seat's partial mark. Under four fails and leaves both marks where they
    started. Two sixes are still only a six — critical does not apply on a
    zero-dice pool. Stress on this seat and every resource on the other seat
    stay put. Catalog campaigns still roll zero-dice through
    ``Engine.system_check``; positive-dots keep-highest stays on
    ``fitd_action_document``.
    """
    action = construct(
        "action", "Zero-dice action",
        [
            {"op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6,
             "mode": "sum", "keep": "lowest", "keep_n": 1},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"lit": 4}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "full", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "total"}, {"lit": 6}],
            }},
            {"op": "branch", "when": {"ref": "full"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ], "else": [
                {"op": "branch", "when": {"ref": "success"}, "then": [
                    {"op": "adjust", "resource": "partial", "amount": {"lit": 1}},
                ]},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "partial", "type": "number", "value": {"ref": "resource.partial"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
            {"name": "partial", "type": "number"},
        ],
    )
    action["player_action"] = True
    return document(
        [action],
        revision="m2-fitd-zero",
        resources=[
            {"id": "rating", "label": "Prowl", "min": 0, "max": 4,
             "initial": int(rating), "owner": "personal", "sheet": {"action": CHECK_ACTION}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "partial", "label": "Partial", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "stress", "label": "Stress", "min": 0, "max": 9,
             "initial": 0, "owner": "personal", "sheet": {"stress": True}},
        ],
    )
def fitd_resist_document(*, rating: int = 2, stress: int = 0) -> dict:
    """Roll this seat's resistance dice, keep the highest, and take the stress.

    The pool size is that seat's own Prowl rating, seeded at one or more.
    ``keep: highest`` with ``keep_n`` 1 keeps one face as the total. Stress
    rises by ``max(0, 6 - kept)``. A six costs nothing. Resist always marks
    the pass. Stress that would pass the track max clamps at that max; trauma
    fill stays on the catalog. Critical clear (two sixes on a non-zero rating)
    stays on the FitD catalog. The other seat's stress is not read. Action
    rolls and zero-dice keep-lowest stay on their documents. Push, assist,
    harm, and clocks stay on the FitD catalog.
    """
    dots = max(1, int(rating))
    resist = construct(
        "resist", "Resistance roll",
        [
            {"op": "roll", "as": "die", "count": {"ref": "resource.rating"}, "sides": 6,
             "mode": "sum", "keep": "highest", "keep_n": 1},
            {"op": "set", "name": "kept", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "set", "name": "stress_delta", "type": "number", "value": {
                "calc": "max", "of": [
                    {"lit": 0},
                    {"calc": "sub", "of": [{"lit": 6}, {"ref": "kept"}]},
                ],
            }},
            {"op": "adjust", "resource": "stress", "amount": {"ref": "stress_delta"}},
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"lit": True, "type": "boolean"}},
            {"op": "set", "name": "stress", "type": "number",
             "value": {"ref": "resource.stress"}},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "kept", "type": "number"},
            {"name": "stress_delta", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "stress", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    )
    resist["player_action"] = True
    return document(
        [resist],
        revision="m2-fitd-resist",
        resources=[
            {"id": "rating", "label": "Prowl", "min": 0, "max": 4,
             "initial": dots, "owner": "personal", "sheet": {"action": CHECK_ACTION}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "stress", "label": "Stress", "min": 0, "max": 9,
             "initial": max(0, int(stress)), "owner": "personal", "sheet": {"stress": True}},
        ],
    )

def fitd_fortune_document(*, pool: int = 3, zero: int = 0) -> dict:
    """Roll an authored fortune pool, or two dice keep-lowest when zero.

    The GM supplies the pool size as ``resource.rating`` (default three).
    ``keep: highest`` with ``keep_n`` 1 keeps one face as the total. When
    ``value.zero`` is set, the pool is two d6 with ``keep: lowest`` instead.
    A six marks the pass. A four or five is a partial that still succeeds and
    raises that seat's partial mark. Under four fails and leaves both marks
    where they started. Stress on this seat and every resource on the other
    seat stay put. Action, zero-dice action, and resistance stay on their
    documents. Catalog campaigns still roll fortune through
    ``Engine.system_check``.
    """
    fortune = construct(
        "fortune", "Fortune roll",
        [
            {"op": "branch", "when": {"ref": "value.zero"}, "then": [
                {"op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6,
                 "mode": "sum", "keep": "lowest", "keep_n": 1},
            ], "else": [
                {"op": "roll", "as": "die", "count": {"ref": "resource.rating"}, "sides": 6,
                 "mode": "sum", "keep": "highest", "keep_n": 1},
            ]},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"lit": 4}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "full", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "total"}, {"lit": 6}],
            }},
            {"op": "branch", "when": {"ref": "full"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ], "else": [
                {"op": "branch", "when": {"ref": "success"}, "then": [
                    {"op": "adjust", "resource": "partial", "amount": {"lit": 1}},
                ]},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "partial", "type": "number", "value": {"ref": "resource.partial"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
            {"name": "partial", "type": "number"},
        ],
    )
    fortune["player_action"] = True
    return document(
        [fortune],
        revision="m2-fitd-fortune",
        resources=[
            {"id": "rating", "label": "Pool", "min": 0, "max": 6,
             "initial": max(0, int(pool)), "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "partial", "label": "Partial", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "stress", "label": "Stress", "min": 0, "max": 9,
             "initial": 0, "owner": "personal", "sheet": {"stress": True}},
        ],
        values=[{
            "id": "zero", "label": "Zero dice", "type": "number",
            "initial": 1 if int(zero) else 0,
        }],
    )


def fitd_stress_document(*, stress: int = 0) -> dict:
    """Spend authored stress for push yourself or assist. No die.

    Push costs ``value.push`` (default 2). Assist costs ``value.assist``
    (default 1). Each spend raises that seat's personal stress and marks the
    pass. A spend that would pass the track max is refused before the cost, so
    stress stays where it started. Trauma fill, harm, clocks, and the extra
    die a catalog push can buy stay on the FitD catalog. Resistance stress
    stays on ``fitd_resist_document``. The other seat's stress is not read.
    """
    push_cost = 2
    assist_cost = 1
    push = construct(
        "push", "Push yourself",
        [
            {"op": "adjust", "resource": "stress", "amount": {"ref": "value.push"}},
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"lit": True, "type": "boolean"}},
            {"op": "set", "name": "stress", "type": "number",
             "value": {"ref": "resource.stress"}},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        available={"calc": "lte", "of": [
            {"calc": "add", "of": [{"ref": "resource.stress"}, {"ref": "value.push"}]},
            {"lit": 9},
        ]},
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "stress", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    )
    assist = construct(
        "assist", "Assist",
        [
            {"op": "adjust", "resource": "stress", "amount": {"ref": "value.assist"}},
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"lit": True, "type": "boolean"}},
            {"op": "set", "name": "stress", "type": "number",
             "value": {"ref": "resource.stress"}},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        available={"calc": "lte", "of": [
            {"calc": "add", "of": [{"ref": "resource.stress"}, {"ref": "value.assist"}]},
            {"lit": 9},
        ]},
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "stress", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    )
    push["player_action"] = True
    assist["player_action"] = True
    return document(
        [push, assist],
        revision="m2-fitd-stress",
        resources=[
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "stress", "label": "Stress", "min": 0, "max": 9,
             "initial": max(0, int(stress)), "owner": "personal", "sheet": {"stress": True}},
        ],
        values=[
            {"id": "push", "label": "Push cost", "type": "number", "initial": push_cost},
            {"id": "assist", "label": "Assist cost", "type": "number", "initial": assist_cost},
        ],
    )


def icrpg_attempt_document(*, target: int = 12, stat: int = 0) -> dict:
    """Roll a d20, add this seat's own DEX, and compare it with the room target.

    The total is the natural face plus that seat's own stat. A tie or a higher
    total marks the pass. A natural 20 always succeeds, even when the total is
    still under the target. A miss leaves the mark and hit points where they
    started. The other seat's stat is not read. Hard and easy target shifts,
    effort dice, wear, dying, and timers stay on the catalog.
    """
    attempt = construct(
        "attempt", "Attempt",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "resource.stat"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "critical", "type": "boolean", "value": {
                "calc": "eq", "of": [
                    {"read": "die", "reading": "sum"},
                    {"lit": 20},
                ],
            }},
            {"op": "branch", "when": {"ref": "critical"}, "then": [
                {"op": "set", "name": "success", "type": "boolean",
                 "value": {"lit": True, "type": "boolean"}},
            ]},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    attempt["player_action"] = True
    return document(
        [attempt],
        revision="m2-icrpg-attempt",
        resources=[
            {"id": "stat", "label": "DEX", "min": -5, "max": 20,
             "initial": int(stat), "owner": "personal", "sheet": {"stat": CHECK_STAT}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Room target", "type": "number", "initial": int(target),
        }],
    )


def fourth_skill_document(*, target: int = 12) -> dict:
    """Roll a d20, add this seat's own sheet bonus, and compare it with the DC.

    Wisdom is the bonus. A tie or a higher total marks the pass for the acting seat. One point under leaves that mark
    at zero, and it does not change hit points. Strength on the same sheet is
    not added, and neither is the other seat's bonus. Degree labels
    (critical / fail / critical-fail) stay on the catalog. Attack without
    degrees, Draw Steel, Trespasser, surge spend, bloodied, and skill challenge
    stay on the catalog.
    """
    skill = construct(
        "skill", "Skill check",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "resource.modifier"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    skill["player_action"] = True
    return document(
        [skill],
        revision="m2-fourth-skill",
        resources=[
            {"id": "modifier", "label": "Bonus", "min": -5, "max": 20,
             "initial": 0, "owner": "personal", "sheet": {"modifier": CHECK_ABILITY}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Difficulty", "type": "number", "initial": int(target),
        }],
    )


def react_document() -> dict:
    """Spend one Brawn and roll iron against a blow that is already standing.

    The enemy face is 1 and the armour is 1, so the blow would hit. The
    reaction costs one Brawn and its defence is 2. Meeting that face raises
    the defence, and the blow would miss. A cost of two is refused before
    anything is spent. A blow that was never staged is refused the same way.
    The die itself does not change.
    """
    held = construct(
        "react", "React",
        [{"op": "react", "die": "iron", "blow": "incoming", "attribute": "Brawn", "cost": 1, "defence": 2}],
    )
    short = construct(
        "react_short", "React short",
        [{"op": "react", "die": "iron", "blow": "incoming", "attribute": "Brawn", "cost": 2, "defence": 2}],
    )
    idle = construct(
        "react_idle", "React with nothing incoming",
        [{"op": "react", "die": "iron", "blow": "quiet", "attribute": "Brawn", "cost": 1, "defence": 2}],
    )
    for row in (held, short, idle):
        row["player_action"] = True
    return document(
        [held, short, idle],
        revision="m2-react",
        dice=[{
            "id": "iron", "cap": 1,
            "faces": [{}, {}, {}, {}],
        }],
        pools={"Brawn": 1},
        blows=[{"id": "incoming", "face": 1, "ac": 1, "to_hit": 0}],
    )


def strike_document() -> dict:
    """Spend one Brawn from this seat's pool to wound the other seat.

    The point is named on the step. A missing point is refused before the
    roll, and the other seat's pool stays. A natural 1 misses and still
    spends. A natural 20 hits for the flat wound and is not doubled.
    React, the enemy blow, the dock clock, and hurt faces stay on the catalog.
    """
    strike = construct(
        "strike", "Strike",
        [{"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10,
          "cost": 1, "sides": 20, "auto_hit": 20, "auto_miss": 1}],
    )
    bare = construct(
        "strike_bare", "Strike bare",
        [{"op": "strike", "attribute": "Finesse", "damage": 1, "ac": 10,
          "cost": 1, "sides": 20, "auto_hit": 20, "auto_miss": 1}],
    )
    strike["player_action"] = True
    bare["player_action"] = True
    return document(
        [strike, bare],
        revision="m2-strike",
        pool={"Brawn": 1},
    )


def change_face_document() -> dict:
    """Spend one face point to write Brawn on the blank face of iron.

    Face 1 already shows Brawn, so that seat's proficiency starts at one.
    The blank face takes the point and the proficiency becomes two. A face
    that is already full is refused before the point is spent. The other
    seat keeps the die it started with.
    """
    change = construct(
        "change_face", "Change a face",
        [{"op": "face", "resource": "brawn", "die": "iron", "index": 0, "attribute": "Brawn"}],
        cost=[{"resource": "face_points", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.face_points"}, {"lit": 1}]},
    )
    full = construct(
        "raise_full", "Raise a full face",
        [{"op": "face", "resource": "brawn", "die": "iron", "index": 1, "attribute": "Brawn"}],
        cost=[{"resource": "face_points", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.face_points"}, {"lit": 1}]},
    )
    change["player_action"] = True
    full["player_action"] = True
    return document(
        [change, full],
        revision="m2-change-face",
        resources=[
            {"id": "face_points", "label": "Face points", "min": 0, "max": 9,
             "initial": 1, "owner": "personal"},
            {"id": "brawn", "label": "Brawn", "min": 0, "max": 9,
             "initial": 1, "owner": "personal"},
        ],
        dice=[{
            "id": "iron", "cap": 1,
            "faces": [{}, {"Brawn": 1}, {}, {}],
        }],
    )


def _percentile_steps(keep: str) -> list:
    """Two tens dice and one units die. Face 10 is zero, then keep one tens digit.

    ``lowest`` is the digit that helps. ``highest`` is the same roll kept the
    other way. Zero and zero read as 100. At or under this seat's rating grants
    one found mark. A miss records the roll and leaves found where it was.
    """
    return [
        {"op": "roll", "as": "tens", "count": {"lit": 2}, "sides": 10,
         "mode": "sum", "keep": keep, "keep_n": 1, "zero": 10},
        {"op": "roll", "as": "units", "count": {"lit": 1}, "sides": 10,
         "mode": "sum", "zero": 10},
        {"op": "set", "name": "scaled", "type": "number", "value": {
            "calc": "mul", "of": [{"read": "tens", "reading": "sum"}, {"lit": 10}],
        }},
        {"op": "set", "name": "summed", "type": "number", "value": {
            "calc": "add", "of": [{"ref": "scaled"}, {"read": "units", "reading": "sum"}],
        }},
        {"op": "set", "name": "blank", "type": "boolean", "value": {
            "calc": "eq", "of": [{"ref": "summed"}, {"lit": 0}],
        }},
        {"op": "branch", "when": {"ref": "blank"}, "then": [
            {"op": "set", "name": "summed", "type": "number", "value": {"lit": 100}},
        ]},
        {"op": "set", "name": "total", "type": "number", "value": {"ref": "summed"}},
        {"op": "adjust", "resource": "shown", "set": {"ref": "total"}},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "calc": "lte", "of": [{"ref": "total"}, {"ref": "resource.spot"}],
        }},
        {"op": "branch", "when": {"ref": "success"}, "then": [
            {"op": "adjust", "resource": "found", "amount": {"lit": 1}},
        ]},
        {"op": "set", "name": "found", "type": "number", "value": {"ref": "resource.found"}},
        {"op": "commit"},
    ]


# The seated invoke reads this ladder rating from the acting character.
FATE_SKILL = "Fight"
# Four dice. Each d3 face minus 2 is one Fudge face, so the sum loses 8.
_FUDGE_DICE = 4
_FUDGE_SHIFT = 2


def fate_invoke_document(*, target: int = 4, skill: int = 2, fate: int = 1) -> dict:
    """Spend one fate point to add +2 to a 4dF roll, then compare it with the target.

    Four dice of three faces. A face of 1 reads as −1, a face of 2 as 0, and a
    face of 3 as +1, because the sum of those dice loses two for each die.
    That seat's Fight rating is added. A point on hand spends one and adds +2.
    A tie or a higher total marks the pass. A missing point spends nothing and
    adds nothing. The other seat's points are not read.
    """
    invoke = construct(
        "invoke", "Invoke",
        [
            {"op": "roll", "as": "dice", "count": {"lit": _FUDGE_DICE}, "sides": 3, "mode": "sum"},
            {"op": "set", "name": "natural", "type": "number", "value": {
                "calc": "sub", "of": [
                    {"read": "dice", "reading": "sum"},
                    {"lit": _FUDGE_DICE * _FUDGE_SHIFT},
                ],
            }},
            {"op": "set", "name": "holding", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "resource.fate"}, {"lit": 1}],
            }},
            {"op": "set", "name": "bonus", "type": "number", "value": {"lit": 0}},
            {"op": "branch", "when": {"ref": "holding"}, "then": [
                {"op": "adjust", "resource": "fate", "amount": {"lit": -1}},
                {"op": "set", "name": "bonus", "type": "number", "value": {"lit": 2}},
            ]},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"ref": "natural"},
                    {"ref": "resource.fight"},
                    {"ref": "bonus"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "adjust", "resource": "shown", "set": {"ref": "total"}},
            {"op": "set", "name": "fate", "type": "number", "value": {"ref": "resource.fate"}},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "natural", "type": "number"},
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "bonus", "type": "number"},
            {"name": "fate", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    )
    invoke["player_action"] = True
    return document(
        [invoke],
        revision="m2-fate-invoke",
        resources=[
            {"id": "fate", "label": "Fate points", "min": 0, "max": 20,
             "initial": int(fate), "owner": "personal", "sheet": {"fate_points": True}},
            {"id": "fight", "label": "Fight", "min": -4, "max": 12,
             "initial": int(skill), "owner": "personal", "sheet": {"skill": FATE_SKILL}},
            {"id": "shown", "label": "Shown total", "min": -20, "max": 40,
             "initial": 0, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Opposition", "type": "number", "initial": int(target),
        }],
    )


def gumshoe_clue_document(*, rating: int = 0) -> dict:
    """Grant the blotter-page fact when this seat's investigative rating is trained.

    No die is rolled. Evidence Collection is the rating. A rating of one or
    more grants the declared fact for the acting seat. A rating of zero is
    refused before the grant, so the fact stays unset. Spends that buy extras,
    general ability tests, contests, and Health or Stability refresh stay on
    the catalog. The other seat's rating is not read.
    """
    clue = construct(
        "clue", "Find the clue",
        [
            {"op": "emit", "for": "scenario", "event": "learn",
             "payload": {"fact": CLUE_FACT}},
        ],
        available={"calc": "gte", "of": [{"ref": "resource.rating"}, {"lit": 1}]},
    )
    clue["player_action"] = True
    return document(
        [clue],
        revision="m2-gumshoe-clue",
        resources=[
            {"id": "rating", "label": CLUE_ABILITY, "min": 0, "max": 9,
             "initial": int(rating), "owner": "personal", "sheet": {"investigative": CLUE_ABILITY}},
        ],
        facts=[CLUE_FACT],
    )


def gumshoe_spend_document(*, rating: int = 0) -> dict:
    """Spend one point from this seat's investigative pool to buy an extra clue.

    No die is rolled. Evidence Collection is the pool. A pool of one or more
    pays the cost, then grants the declared extra fact. A pool of zero is
    refused before the spend, so the extra fact stays unset. The core clue
    stays on ``gumshoe_clue_document``. General ability tests, contests,
    damage, and Health or Stability refresh stay on the catalog. The other
    seat's pool is not read.
    """
    spend = construct(
        "spend", "Spend for an extra clue",
        [
            {"op": "emit", "for": "scenario", "event": "learn",
             "payload": {"fact": CLUE_EXTRA_FACT}},
        ],
        cost=[{"resource": "rating", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.rating"}, {"lit": 1}]},
    )
    spend["player_action"] = True
    return document(
        [spend],
        revision="m2-gumshoe-spend",
        resources=[
            {"id": "rating", "label": CLUE_ABILITY, "min": 0, "max": 9,
             "initial": int(rating), "owner": "personal",
             "sheet": {"investigative": CLUE_ABILITY}},
        ],
        facts=[CLUE_EXTRA_FACT],
    )


def osr_save_document(*, target: int = 12) -> dict:
    """Roll a natural d20 and succeed at or over the save target.

    The die is the total. A tie or a higher face marks the pass for the
    acting seat. One point under leaves that mark at zero, and it does not
    change hit points. Torch, ration, and arrow counts, wandering checks,
    thief percentages, and morale stay on the catalog. The other seat is
    not read.
    """
    save = construct(
        "save", "Save throw",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "read": "die", "reading": "sum",
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    save["player_action"] = True
    return document(
        [save],
        revision="m2-osr-save",
        resources=[
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Save", "type": "number", "initial": int(target),
        }],
    )


def amber_compare_document(*, target: int = 2, rank: int = 0) -> dict:
    """Compare this seat's Warfare rank with an authored opponent rank. No die.

    That seat's own Warfare is copied into ``resource.rank``. The opponent is
    ``value.target`` only — the other seat's sheet is not read. Lower number
    wins, so ``lower_wins`` marks the pass when this seat's rank is at or under
    the target, including a tie. An outranked seat leaves the mark at zero.
    Footing overrides, powers, the creation auction, and stuff stay on the
    catalog. Unranked zero on the catalog still loses to a positive rank there.
    """
    compare = construct(
        "compare", "Rank compare",
        [
            {"op": "compare", "as": "margin", "left": {"ref": "resource.rank"},
             "right": {"ref": "value.target"}, "lower_wins": True},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    compare["player_action"] = True
    return document(
        [compare],
        revision="m2-amber-compare",
        resources=[
            {"id": "rank", "label": COMPARE_RANK, "min": 0, "max": 99,
             "initial": int(rank), "owner": "personal", "sheet": {"attribute": COMPARE_RANK}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Opponent rank", "type": "number",
            "initial": int(target),
        }],
    )


def amber_footing_document(*, target: int = 2, rank: int = 0) -> dict:
    """Change the footing from this seat's Warfare rank. No die.

    That seat's own Warfare is copied into ``resource.rank``. The opponent is
    ``value.target`` only — the other seat's sheet is not read. Lower number is
    better, so ``lower_wins`` with a strict margin marks the footing change when
    this seat's rank is under the target. A tie or an outranked seat leaves the
    mark at zero. ``leave`` ends the exchange without requiring a better rank
    and raises the leave mark instead. Powers, the creation auction, and stuff
    stay on the catalog. Builtin Amber campaigns still change footing through
    ``Engine.system_check``.
    """
    footing = construct(
        "footing", "Change the footing",
        [
            {"op": "compare", "as": "margin", "left": {"ref": "resource.rank"},
             "right": {"ref": "value.target"}, "lower_wins": True},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "leave", "type": "number", "value": {"ref": "resource.leave"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
            {"name": "leave", "type": "number"},
        ],
    )
    leave = construct(
        "leave", "Leave the exchange",
        [
            {"op": "adjust", "resource": "leave", "amount": {"lit": 1}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "resource.leave"}, {"lit": 1}],
            }},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "leave", "type": "number", "value": {"ref": "resource.leave"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
            {"name": "leave", "type": "number"},
        ],
    )
    footing["player_action"] = True
    leave["player_action"] = True
    return document(
        [footing, leave],
        revision="m2-amber-footing",
        resources=[
            {"id": "rank", "label": COMPARE_RANK, "min": 0, "max": 99,
             "initial": int(rank), "owner": "personal", "sheet": {"attribute": COMPARE_RANK}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "leave", "label": "Leave", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "target", "label": "Opponent rank", "type": "number",
            "initial": int(target),
        }],
    )


def amber_power_document(*, power: int = 0) -> dict:
    """Use an authored power flag. No die, and no behaviour from the power name.

    ``resource.power`` is the authored flag. A flag of one or more grants the
    declared fact and marks the pass. A flag of zero is refused before the
    grant. The procedure does not read Pattern, Logrus, Trump, or Shape
    Shifting as names. Rank compare and footing stay on their documents. The
    creation auction and stuff stay on the catalog. The other seat is not read.
    """
    use = construct(
        "power", "Use the declared power",
        [
            {"op": "emit", "for": "scenario", "event": "learn",
             "payload": {"fact": POWER_FACT}},
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"lit": True, "type": "boolean"}},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        available={"calc": "gte", "of": [{"ref": "resource.power"}, {"lit": 1}]},
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    use["player_action"] = True
    return document(
        [use],
        revision="m2-amber-power",
        resources=[
            {"id": "power", "label": "Declared power", "min": 0, "max": 1,
             "initial": 1 if int(power) else 0, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        facts=[POWER_FACT],
    )


def storyteller_roll_document(*, difficulty: int = 6, dice: int = 5) -> dict:
    """Roll a fixed pool of d10s and succeed on net successes at the difficulty.

    Each face at or over ``value.difficulty`` is a success. Ones cancel one
    success each through ``cancel_ones`` on the successes mode. Net successes
    of one or more mark the pass. Zero net with any ones is a botch and leaves
    the mark alone, as does a plain miss with no ones. The instrument stays
    unset so a seat can offer the roll. Exploding tens, soak, willpower,
    initiative, and health penalties stay on the catalog. Vampire and World of
    Darkness overlays stay authored there. The other seat is not read.
    """
    pool = construct(
        "roll", "Pool roll",
        [
            {"op": "roll", "as": "die", "count": {"lit": int(dice)}, "sides": 10,
             "mode": "successes", "success_at": {"ref": "value.difficulty"},
             "cancel_ones": True},
            {"op": "set", "name": "successes", "type": "number", "value": {
                "read": "die", "reading": "successes",
            }},
            {"op": "set", "name": "ones", "type": "number", "value": {
                "calc": "sub", "of": [
                    {"read": "die", "reading": "count", "at": {"lit": 1}},
                    {"read": "die", "reading": "count", "at": {"lit": 2}},
                ],
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "successes"}, {"lit": 1}],
            }},
            {"op": "set", "name": "botch", "type": "boolean", "value": {
                "all": [
                    {"calc": "eq", "of": [{"ref": "successes"}, {"lit": 0}]},
                    {"calc": "gt", "of": [{"ref": "ones"}, {"lit": 0}]},
                ],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "successes", "type": "number"},
            {"name": "ones", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "botch", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    pool["player_action"] = True
    return document(
        [pool],
        revision="m2-storyteller-roll",
        resources=[
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "difficulty", "label": "Difficulty", "type": "number",
            "initial": int(difficulty),
        }],
    )

def storyteller_soak_document(*, difficulty: int = 6, dice: int = 5) -> dict:
    """Roll a fixed soak pool of d10s and raise soaked by net successes.

    Each face at or over ``value.difficulty`` is a success. Ones cancel one
    success each through ``cancel_ones`` on the successes mode. Net successes
    raise personal ``soaked`` by that count. Zero net (a miss or a botch)
    leaves soaked at zero. The instrument stays unset so a seat can offer the
    soak. Exploding tens, willpower, initiative, and health penalties stay on
    the catalog. Vampire and World of Darkness overlays stay authored there.
    The other seat is not read.
    """
    pool = construct(
        "soak", "Soak",
        [
            {"op": "roll", "as": "die", "count": {"lit": int(dice)}, "sides": 10,
             "mode": "successes", "success_at": {"ref": "value.difficulty"},
             "cancel_ones": True},
            {"op": "set", "name": "successes", "type": "number", "value": {
                "read": "die", "reading": "successes",
            }},
            {"op": "set", "name": "ones", "type": "number", "value": {
                "calc": "sub", "of": [
                    {"read": "die", "reading": "count", "at": {"lit": 1}},
                    {"read": "die", "reading": "count", "at": {"lit": 2}},
                ],
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "successes"}, {"lit": 1}],
            }},
            {"op": "set", "name": "botch", "type": "boolean", "value": {
                "all": [
                    {"calc": "eq", "of": [{"ref": "successes"}, {"lit": 0}]},
                    {"calc": "gt", "of": [{"ref": "ones"}, {"lit": 0}]},
                ],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "soaked", "amount": {"ref": "successes"}},
            ]},
            {"op": "set", "name": "soaked", "type": "number",
             "value": {"ref": "resource.soaked"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "successes", "type": "number"},
            {"name": "ones", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "botch", "type": "boolean"},
            {"name": "soaked", "type": "number"},
        ],
    )
    pool["player_action"] = True
    return document(
        [pool],
        revision="m2-storyteller-soak",
        resources=[
            {"id": "soaked", "label": "Soaked", "min": 0, "max": 99,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "difficulty", "label": "Difficulty", "type": "number",
            "initial": int(difficulty),
        }],
    )
def storyteller_willpower_document(*, willpower: int = 1, successes: int = 0) -> dict:
    """Spend one Willpower for one automatic success. No die.

    Catalog ``willpower_success`` adds one automatic success per point spent.
    This seat pays one from personal ``willpower`` through the cost, then raises
    personal ``successes`` by one. Willpower of zero is refused before the spend,
    so successes stay put. ``apply_willpower`` that boosts an existing roll,
    exploding tens, initiative, and health penalties stay on the catalog.
    Vampire and World of Darkness overlays stay authored there. The other seat
    is not read.
    """
    spend = construct(
        "willpower", "Spend Willpower",
        [
            {"op": "adjust", "resource": "successes", "amount": {"lit": 1}},
        ],
        cost=[{"resource": "willpower", "amount": 1}],
        available={"calc": "gte", "of": [{"ref": "resource.willpower"}, {"lit": 1}]},
    )
    spend["player_action"] = True
    return document(
        [spend],
        revision="m2-storyteller-willpower",
        resources=[
            {"id": "willpower", "label": "Willpower", "min": 0, "max": 10,
             "initial": int(willpower), "owner": "personal"},
            {"id": "successes", "label": "Successes", "min": 0, "max": 99,
             "initial": int(successes), "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
    )


def _exploding_pool_document(
    *, revision: str, difficulty: int, again: int, dice: int, blurb: str,
) -> dict:
    """Shared exploding d10 pool. ``again`` is an authored threshold, not a family name."""
    pool = construct(
        "explode", "Exploding pool",
        [
            {"op": "roll", "as": "die", "count": {"lit": int(dice)}, "sides": 10,
             "mode": "successes", "success_at": {"ref": "value.difficulty"}},
            {"op": "set", "name": "successes", "type": "number", "value": {
                "read": "die", "reading": "successes",
            }},
            {"op": "set", "name": "exploded", "type": "number", "value": {
                "read": "die", "reading": "count",
                "at": {"ref": "value.again"},
            }},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [{"ref": "successes"}, {"ref": "exploded"}],
            }},
            {"op": "adjust", "resource": "exploded", "amount": {"ref": "exploded"}},
            {"op": "branch", "when": {
                "calc": "gte", "of": [{"ref": "exploded"}, {"lit": 1}],
            }, "then": [
                {"op": "roll", "as": "extra", "count": {"ref": "exploded"},
                 "sides": 10, "mode": "successes",
                 "success_at": {"ref": "value.difficulty"},
                 "again": int(again)},
                {"op": "set", "name": "grown", "type": "number", "value": {
                    "calc": "add", "of": [
                        {"ref": "successes"},
                        {"read": "extra", "reading": "successes"},
                    ],
                }},
            ], "else": [
                {"op": "set", "name": "grown", "type": "number",
                 "value": {"ref": "successes"}},
            ]},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "total"}, {"lit": 1}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"ref": "total"}},
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "exploded", "type": "number",
             "value": {"ref": "resource.exploded"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "successes", "type": "number"},
            {"name": "exploded", "type": "number"},
            {"name": "total", "type": "number"},
            {"name": "grown", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    pool["player_action"] = True
    doc = document(
        [pool],
        revision=revision,
        resources=[
            {"id": "exploded", "label": "Exploded", "min": 0, "max": 99,
             "initial": 0, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 99,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[
            {
                "id": "difficulty", "label": "Difficulty", "type": "number",
                "initial": int(difficulty),
            },
            {
                "id": "again", "label": "Again", "type": "number",
                "initial": int(again),
            },
        ],
    )
    doc["_blurb"] = blurb
    return doc


def _again_pool_document(
    *, revision: str, difficulty: int, again: int, dice: int, blurb: str,
) -> dict:
    """Explode on the first roll. Faces at ``again`` append to the same capture."""
    pool = construct(
        "explode", "Exploding pool",
        [
            {"op": "roll", "as": "die", "count": {"lit": int(dice)}, "sides": 10,
             "mode": "successes", "success_at": {"ref": "value.difficulty"},
             "again": int(again)},
            {"op": "set", "name": "successes", "type": "number", "value": {
                "read": "die", "reading": "successes",
            }},
            {"op": "set", "name": "exploded", "type": "number", "value": {
                "read": "die", "reading": "count",
                "at": {"ref": "value.again"},
            }},
            {"op": "adjust", "resource": "exploded", "amount": {"ref": "exploded"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "successes"}, {"lit": 1}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"ref": "successes"}},
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "exploded", "type": "number",
             "value": {"ref": "resource.exploded"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "successes", "type": "number"},
            {"name": "exploded", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    pool["player_action"] = True
    doc = document(
        [pool],
        revision=revision,
        resources=[
            {"id": "exploded", "label": "Exploded", "min": 0, "max": 99,
             "initial": 0, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 99,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[
            {
                "id": "difficulty", "label": "Difficulty", "type": "number",
                "initial": int(difficulty),
            },
            {
                "id": "again", "label": "Again", "type": "number",
                "initial": int(again),
            },
        ],
    )
    doc["_blurb"] = blurb
    return doc


def storyteller_again_document(
    *, difficulty: int = 8, again: int = 10, dice: int = 3,
) -> dict:
    """Storyteller pool that appends explode faces to the first capture."""
    doc = _again_pool_document(
        revision="m2-storyteller-again",
        difficulty=difficulty, again=again, dice=dice,
        blurb="storyteller",
    )
    doc.pop("_blurb", None)
    return doc


def storyteller_explode_document(
    *, difficulty: int = 8, again: int = 10, dice: int = 3,
) -> dict:
    """Roll a fixed d10 pool that explodes at the authored again threshold.

    Faces at or over ``again`` draw another die of the same size, up to the
    engine explosion budget. Classic ones-cancel stays off. The first pool
    counts successes, then adds one extra success per exploded face. Extra
    dice still roll, and successes on that grown draw are published as
    ``grown``. A miss leaves mark and hit points at their start.
    The instrument stays unset. Initiative and health penalties stay on the
    catalog. Vampire and World of Darkness overlays have their own seated
    explode documents. Catalog builtin campaigns still expand explode dice
    through ``Engine.system_check``. The other seat is not read.
    """
    doc = _exploding_pool_document(
        revision="m2-storyteller-explode",
        difficulty=difficulty, again=again, dice=dice,
        blurb="storyteller",
    )
    doc.pop("_blurb", None)
    return doc


def year_zero_push_document(
    *,
    dice: int = 4,
    success_on: int = 6,
    need: int = 1,
) -> dict:
    """Spend one attribute damage, re-roll a fixed d6 pool, and count hits.

    The push costs the body first: that seat's personal ``attribute_damage``
    rises by one before the dice land. Faces at or over ``value.success_on``
    are hits. Meeting ``value.need`` marks the pass. A miss leaves the mark
    where it started and still keeps the damage. The other seat is not read.
    Skill tests, retained hits from a prior roll, and healing attribute damage
    stay on ``year_zero_retain_document`` or the Year Zero catalog. The family
    stays authored there.
    """
    push = construct(
        "push", "Push",
        [
            {"op": "adjust", "resource": "attribute_damage", "amount": {"lit": 1}},
            {"op": "roll", "as": "die", "count": {"lit": int(dice)}, "sides": 6,
             "mode": "sum"},
            {"op": "set", "name": "hits", "type": "number", "value": {
                "read": "die", "reading": "count",
                "at": {"ref": "value.success_on"},
            }},
            {"op": "set", "name": "total", "type": "number", "value": {"ref": "hits"}},
            {"op": "compare", "as": "margin", "left": {"ref": "hits"},
             "right": {"ref": "value.need"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "attribute_damage", "type": "number",
             "value": {"ref": "resource.attribute_damage"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "hits", "type": "number"},
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
            {"name": "attribute_damage", "type": "number"},
        ],
    )
    push["player_action"] = True
    return document(
        [push],
        revision="m2-year-zero-push",
        resources=[
            {"id": "attribute_damage", "label": "Attribute damage", "min": 0, "max": 5,
             "initial": 0, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 4, "owner": "personal"},
        ],
        values=[
            {
                "id": "success_on", "label": "Hit on", "type": "number",
                "initial": int(success_on),
            },
            {
                "id": "need", "label": "Hits needed", "type": "number",
                "initial": int(need),
            },
        ],
    )


def year_zero_retain_document(
    *,
    dice: int = 4,
    success_on: int = 6,
    need: int = 1,
) -> dict:
    """Roll a skill pool, keep the hits, then push by re-rolling only the rest.

    ``test`` rolls ``value.dice`` d6 and stores hits at ``value.success_on`` in
    personal ``kept``. Meeting ``value.need`` marks the pass. ``push`` is
    offered only after that test. It raises attribute damage by one, re-rolls
    ``dice - kept`` dice when any remain, and adds the new hits to the retained
    total. A miss still keeps the damage and the retained hits. Healing stays
    on the catalog. The other seat is not read.
    """
    test = construct(
        "test", "Skill test",
        [
            {"op": "roll", "as": "die", "count": {"ref": "value.dice"}, "sides": 6,
             "mode": "sum"},
            {"op": "set", "name": "hits", "type": "number", "value": {
                "read": "die", "reading": "count",
                "at": {"ref": "value.success_on"},
            }},
            {"op": "adjust", "resource": "kept", "amount": {"ref": "hits"}},
            {"op": "adjust", "resource": "rolled", "amount": {"lit": 1}},
            {"op": "compare", "as": "margin", "left": {"ref": "hits"},
             "right": {"ref": "value.need"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "kept", "type": "number",
             "value": {"ref": "resource.kept"}},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        available={"calc": "eq", "of": [{"ref": "resource.rolled"}, {"lit": 0}]},
        outputs=[
            {"name": "hits", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "kept", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    )
    push = construct(
        "push", "Push and keep hits",
        [
            {"op": "adjust", "resource": "attribute_damage", "amount": {"lit": 1}},
            {"op": "set", "name": "remaining", "type": "number", "value": {
                "calc": "max", "of": [
                    {"lit": 0},
                    {"calc": "sub", "of": [
                        {"ref": "value.dice"}, {"ref": "resource.kept"},
                    ]},
                ],
            }},
            {"op": "branch", "when": {
                "calc": "gte", "of": [{"ref": "remaining"}, {"lit": 1}],
            }, "then": [
                {"op": "roll", "as": "die", "count": {"ref": "remaining"},
                 "sides": 6, "mode": "sum"},
                {"op": "set", "name": "fresh", "type": "number", "value": {
                    "read": "die", "reading": "count",
                    "at": {"ref": "value.success_on"},
                }},
            ], "else": [
                {"op": "set", "name": "fresh", "type": "number",
                 "value": {"lit": 0}},
            ]},
            {"op": "adjust", "resource": "kept", "amount": {"ref": "fresh"}},
            {"op": "set", "name": "hits", "type": "number",
             "value": {"ref": "resource.kept"}},
            {"op": "compare", "as": "margin", "left": {"ref": "hits"},
             "right": {"ref": "value.need"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "kept", "type": "number",
             "value": {"ref": "resource.kept"}},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "set", "name": "attribute_damage", "type": "number",
             "value": {"ref": "resource.attribute_damage"}},
            {"op": "commit"},
        ],
        available={"all": [
            {"calc": "gte", "of": [{"ref": "resource.rolled"}, {"lit": 1}]},
            {"calc": "eq", "of": [{"ref": "resource.attribute_damage"}, {"lit": 0}]},
        ]},
        outputs=[
            {"name": "hits", "type": "number"},
            {"name": "fresh", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "kept", "type": "number"},
            {"name": "mark", "type": "number"},
            {"name": "attribute_damage", "type": "number"},
        ],
    )
    test["player_action"] = True
    push["player_action"] = True
    return document(
        [test, push],
        revision="m2-year-zero-retain",
        resources=[
            {"id": "kept", "label": "Retained hits", "min": 0, "max": 20,
             "initial": 0, "owner": "personal"},
            {"id": "rolled", "label": "Rolled", "min": 0, "max": 1,
             "initial": 0, "owner": "personal"},
            {"id": "attribute_damage", "label": "Attribute damage", "min": 0, "max": 5,
             "initial": 0, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 4, "owner": "personal"},
        ],
        values=[
            {"id": "dice", "label": "Pool", "type": "number", "initial": int(dice)},
            {"id": "success_on", "label": "Hit on", "type": "number",
             "initial": int(success_on)},
            {"id": "need", "label": "Hits needed", "type": "number",
             "initial": int(need)},
        ],
    )


def fitd_push_die_document(*, rating: int = 2, stress: int = 0) -> dict:
    """Push yourself: pay authored stress, then roll one extra action die.

    Personal stress rises by ``value.push`` (default 2) before the dice. The
    pool is ``value.rating`` plus one extra d6, keep highest. A spend that
    would pass the track max is refused before the cost. Trauma fill stays on
    ``fitd_trauma_document``. The other seat is not read.
    """
    push = construct(
        "push", "Push yourself",
        [
            {"op": "adjust", "resource": "stress", "amount": {"ref": "value.push"}},
            {"op": "roll", "as": "die", "count": {
                "calc": "add", "of": [{"ref": "value.rating"}, {"lit": 1}],
            }, "sides": 6, "mode": "sum", "keep": "highest", "keep_n": 1},
            {"op": "set", "name": "face", "type": "number", "value": {
                "read": "die", "reading": "highest",
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "face"}, {"lit": 4}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "stress", "type": "number",
             "value": {"ref": "resource.stress"}},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        available={"calc": "lte", "of": [
            {"calc": "add", "of": [{"ref": "resource.stress"}, {"ref": "value.push"}]},
            {"lit": 9},
        ]},
        outputs=[
            {"name": "face", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "stress", "type": "number"},
            {"name": "mark", "type": "number"},
        ],
    )
    push["player_action"] = True
    return document(
        [push],
        revision="m2-fitd-push-die",
        resources=[
            {"id": "stress", "label": "Stress", "min": 0, "max": 9,
             "initial": max(0, int(stress)), "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
        ],
        values=[
            {"id": "push", "label": "Push cost", "type": "number", "initial": 2},
            {"id": "rating", "label": "Rating", "type": "number",
             "initial": max(0, int(rating))},
        ],
    )


def fitd_trauma_document(*, stress: int = 9, trauma: int = 0) -> dict:
    """Fill trauma when stress meets the track max.

    Personal trauma rises by one and stress returns to zero. A trauma track
    already at ``value.max_trauma`` is refused. The other seat is not read.
    """
    fill = construct(
        "trauma", "Take trauma",
        [
            {"op": "adjust", "resource": "trauma", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "stress", "amount": {
                "calc": "sub", "of": [{"lit": 0}, {"ref": "resource.stress"}],
            }},
            {"op": "set", "name": "trauma", "type": "number",
             "value": {"ref": "resource.trauma"}},
            {"op": "set", "name": "stress", "type": "number",
             "value": {"ref": "resource.stress"}},
            {"op": "commit"},
        ],
        available={"all": [
            {"calc": "gte", "of": [{"ref": "resource.stress"}, {"lit": 9}]},
            {"calc": "lt", "of": [
                {"ref": "resource.trauma"}, {"ref": "value.max_trauma"},
            ]},
        ]},
        outputs=[
            {"name": "trauma", "type": "number"},
            {"name": "stress", "type": "number"},
        ],
    )
    fill["player_action"] = True
    return document(
        [fill],
        revision="m2-fitd-trauma",
        resources=[
            {"id": "stress", "label": "Stress", "min": 0, "max": 9,
             "initial": max(0, int(stress)), "owner": "personal"},
            {"id": "trauma", "label": "Trauma", "min": 0, "max": 4,
             "initial": max(0, int(trauma)), "owner": "personal"},
        ],
        values=[
            {"id": "max_trauma", "label": "Trauma max", "type": "number",
             "initial": 4},
        ],
    )


def fitd_harm_document(*, level: int = 1) -> dict:
    """Record authored harm on this seat. Level 2 takes a die on later actions."""
    harm = construct(
        "harm", "Take harm",
        [
            {"op": "adjust", "resource": "harm", "amount": {"ref": "value.level"}},
            {"op": "set", "name": "harm", "type": "number",
             "value": {"ref": "resource.harm"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "harm", "type": "number"}],
    )
    harm["player_action"] = True
    return document(
        [harm],
        revision="m2-fitd-harm",
        resources=[
            {"id": "harm", "label": "Harm", "min": 0, "max": 4,
             "initial": 0, "owner": "personal"},
        ],
        values=[
            {"id": "level", "label": "Harm level", "type": "number",
             "initial": max(1, int(level))},
        ],
    )


def fitd_clock_document(*, size: int = 6, ticks: int = 2) -> dict:
    """Advance a shared progress clock by authored ticks."""
    clock = construct(
        "clock", "Tick the clock",
        [
            {"op": "adjust", "resource": "clock", "amount": {"ref": "value.ticks"}},
            {"op": "set", "name": "clock", "type": "number",
             "value": {"ref": "resource.clock"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "clock", "type": "number"}],
    )
    clock["player_action"] = True
    return document(
        [clock],
        revision="m2-fitd-clock",
        resources=[
            {"id": "clock", "label": "Progress clock", "min": 0,
             "max": max(1, int(size)), "initial": 0, "owner": "shared"},
        ],
        values=[
            {"id": "ticks", "label": "Ticks", "type": "number",
             "initial": max(0, int(ticks))},
        ],
    )


def gumshoe_spend_two_document(*, rating: int = 0) -> dict:
    """Spend two investigative points to buy an extra clue."""
    spend = construct(
        "spend", "Spend two for an extra clue",
        [
            {"op": "emit", "for": "scenario", "event": "learn",
             "payload": {"fact": CLUE_EXTRA_FACT}},
        ],
        cost=[{"resource": "rating", "amount": 2}],
        available={"calc": "gte", "of": [{"ref": "resource.rating"}, {"lit": 2}]},
    )
    spend["player_action"] = True
    return document(
        [spend],
        revision="m2-gumshoe-spend-two",
        resources=[
            {"id": "rating", "label": CLUE_ABILITY, "min": 0, "max": 9,
             "initial": int(rating), "owner": "personal",
             "sheet": {"investigative": CLUE_ABILITY}},
        ],
        facts=[CLUE_EXTRA_FACT],
    )


def gumshoe_test_document(*, rating: int = 4, difficulty: int = 4) -> dict:
    """Spend from a general pool, roll 1d6, and meet the difficulty."""
    test = construct(
        "test", "General test",
        [
            {"op": "adjust", "resource": "rating", "amount": {
                "calc": "sub", "of": [{"lit": 0}, {"ref": "value.spend"}],
            }},
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "value.spend"},
                ],
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "total"}, {"ref": "value.difficulty"}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        available={"calc": "gte", "of": [
            {"ref": "resource.rating"}, {"ref": "value.spend"},
        ]},
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    test["player_action"] = True
    return document(
        [test],
        revision="m2-gumshoe-test",
        resources=[
            {"id": "rating", "label": "Athletics", "min": 0, "max": 20,
             "initial": int(rating), "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
        ],
        values=[
            {"id": "spend", "label": "Spend", "type": "number", "initial": 1},
            {"id": "difficulty", "label": "Difficulty", "type": "number",
             "initial": int(difficulty)},
        ],
    )


def amber_auction_document(*, bid: int = 1) -> dict:
    """Record an authored auction bid as the seat's rank. No die."""
    auction = construct(
        "auction", "Auction a rank",
        [
            {"op": "adjust", "resource": "rank", "amount": {"ref": "value.bid"}},
            {"op": "emit", "for": "scenario", "event": "learn",
             "payload": {"fact": "auction-rank"}},
            {"op": "set", "name": "rank", "type": "number",
             "value": {"ref": "resource.rank"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "rank", "type": "number"}],
    )
    auction["player_action"] = True
    return document(
        [auction],
        revision="m2-amber-auction",
        resources=[
            {"id": "rank", "label": "Warfare", "min": 0, "max": 99,
             "initial": 0, "owner": "personal"},
        ],
        values=[
            {"id": "bid", "label": "Bid", "type": "number", "initial": int(bid)},
        ],
        facts=["auction-rank"],
    )


def amber_stuff_document(*, stuff: int = 0) -> dict:
    """Record leftover creation stuff as a luck lean. The power name is unread."""
    note = construct(
        "stuff", "Record stuff",
        [
            {"op": "adjust", "resource": "stuff", "amount": {"ref": "value.stuff"}},
            {"op": "emit", "for": "scenario", "event": "learn",
             "payload": {"fact": "stuff-lean"}},
            {"op": "set", "name": "stuff", "type": "number",
             "value": {"ref": "resource.stuff"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "stuff", "type": "number"}],
    )
    note["player_action"] = True
    return document(
        [note],
        revision="m2-amber-stuff",
        resources=[
            {"id": "stuff", "label": "Stuff", "min": -20, "max": 20,
             "initial": 0, "owner": "personal"},
        ],
        values=[
            {"id": "stuff", "label": "Stuff", "type": "number", "initial": int(stuff)},
        ],
        facts=["stuff-lean"],
    )


def hunger_document(*, dice: int = 5, hunger: int = 1, difficulty: int = 6) -> dict:
    """Roll a d10 pool whose last authored hunger dice succeed at 6.

    Hunger count comes from ``value.hunger``, not from a family or overlay name.
    Regular dice succeed at ``value.difficulty``. A miss leaves the mark alone.
    """
    pool = construct(
        "hunger", "Hunger pool",
        [
            {"op": "set", "name": "hungry_n", "type": "number", "value": {
                "calc": "min", "of": [
                    {"ref": "value.dice"},
                    {"calc": "max", "of": [
                        {"lit": 0}, {"ref": "value.hunger"},
                    ]},
                ],
            }},
            {"op": "set", "name": "regular", "type": "number", "value": {
                "calc": "max", "of": [
                    {"lit": 0},
                    {"calc": "sub", "of": [
                        {"ref": "value.dice"}, {"ref": "hungry_n"},
                    ]},
                ],
            }},
            {"op": "branch", "when": {
                "calc": "gte", "of": [{"ref": "regular"}, {"lit": 1}],
            }, "then": [
                {"op": "roll", "as": "die", "count": {"ref": "regular"},
                 "sides": 10, "mode": "sum"},
                {"op": "set", "name": "plain", "type": "number", "value": {
                    "read": "die", "reading": "count",
                    "at": {"ref": "value.difficulty"},
                }},
            ], "else": [
                {"op": "set", "name": "plain", "type": "number",
                 "value": {"lit": 0}},
            ]},
            {"op": "branch", "when": {
                "calc": "gte", "of": [{"ref": "hungry_n"}, {"lit": 1}],
            }, "then": [
                {"op": "roll", "as": "blood", "count": {"ref": "hungry_n"},
                 "sides": 10, "mode": "sum"},
                {"op": "set", "name": "hungry", "type": "number", "value": {
                    "read": "blood", "reading": "count", "at": {"lit": 6},
                }},
            ], "else": [
                {"op": "set", "name": "hungry", "type": "number",
                 "value": {"lit": 0}},
            ]},
            {"op": "set", "name": "successes", "type": "number", "value": {
                "calc": "add", "of": [{"ref": "plain"}, {"ref": "hungry"}],
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "successes"}, {"lit": 1}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"ref": "successes"}},
            ]},
            {"op": "set", "name": "mark", "type": "number",
             "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "successes", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    pool["player_action"] = True
    return document(
        [pool],
        revision="m2-hunger",
        resources=[
            {"id": "mark", "label": "Mark", "min": 0, "max": 99,
             "initial": 0, "owner": "personal"},
            {"id": "hunger", "label": "Hunger", "min": 0, "max": 5,
             "initial": max(0, int(hunger)), "owner": "personal"},
        ],
        values=[
            {"id": "dice", "label": "Pool", "type": "number", "initial": int(dice)},
            {"id": "hunger", "label": "Hunger dice", "type": "number",
             "initial": max(0, int(hunger))},
            {"id": "difficulty", "label": "Difficulty", "type": "number",
             "initial": int(difficulty)},
        ],
    )


# Alias used in some call sites for the same seated Year Zero push.
pool_push_document = year_zero_push_document

def _move_label(move_id: str) -> str:
    return move_id[:1].upper() + move_id[1:] if move_id else move_id


def _authored_frame_move(moves, op: str, shipped_id: str, shipped_label: str) -> tuple[str, str]:
    """Return the authored procedure id and label, or the shipped defaults.

    ``moves`` may key a row by Frame operation or by the shipped id. A missing
    map keeps the shipped words so existing procedure tapes stay put.
    """
    if not moves:
        return shipped_id, shipped_label
    row = None
    if isinstance(moves, dict):
        row = moves.get(op)
        if row is None:
            row = moves.get(shipped_id)
    if row is None:
        return shipped_id, shipped_label
    if isinstance(row, str):
        return row, _move_label(row)
    if isinstance(row, dict):
        move_id = str(row.get("id") or shipped_id)
        label = str(row.get("label") or _move_label(move_id))
        return move_id, label
    if isinstance(row, (tuple, list)) and row:
        move_id = str(row[0])
        label = str(row[1]) if len(row) > 1 else _move_label(move_id)
        return move_id, label
    return shipped_id, shipped_label


def quorum_retrieve_document(
    *, opacity: int = 4, bonus: int = 0, move_id: str = "retrieve", label: str = "Retrieve",
) -> dict:
    """Roll 1d6, add this seat's own retrieve bonus, and meet the opacity.

    The total is the natural face plus that seat's own bonus resource, read
    from the sheet. A tie or a higher total marks the pass. One
    point under leaves the mark and hit points where they started. Style
    (margin ≥ 3) stays a catalog label. Frame digest, recount_drift,
    consensus_sealed, win_predicate, and ``quorum_move`` stay on the catalog.
    The other seat's bonus is not added. ``move_id`` and ``label`` default to
    the shipped Retrieve words; a renamed protocol supplies its own.
    """
    retrieve = construct(
        move_id, label,
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "resource.bonus"},
                ],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"},
             "right": {"ref": "value.opacity"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    retrieve["player_action"] = True
    return document(
        [retrieve],
        revision="m2-quorum-retrieve",
        resources=[
            {"id": "bonus", "label": "Bonus", "min": 0, "max": 6,
             "initial": int(bonus), "owner": "personal", "sheet": {"retrieve_bonus": True}},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "opacity", "label": "Opacity", "type": "number",
            "initial": int(opacity),
        }],
    )

pool_push_document = year_zero_push_document

SEAL_MAX = 281_474_976_710_655  # 12 hex digits, the seated digest width.

_GROUNDED_WARRANT = {
    "id": "carrier", "label": "Carrier", "text": "Carrier holds",
    "cites": ["seed-carrier"], "gap": False,
}
_OPEN_WARRANT = {
    "id": "rumour", "label": "Rumour", "text": "Uncited rumour",
    "cites": [], "gap": False,
}


def _frame_cards(*, grounded=True, empty=False):
    if empty:
        return [], []
    warrant = dict(_GROUNDED_WARRANT if grounded else _OPEN_WARRANT)
    return [warrant["id"]], [warrant]


def quorum_seal_document(
    *, empty: bool = False, digest: int | None = None,
    move_id: str = "seal", label: str = "Seal",
) -> dict:
    """Seal this seat to the live Frame digest. No die.

    The digest is read from the authored Frame pile. An empty Frame is refused
    before the write. ``digest`` remains accepted so an older caller still
    builds a document; the live Frame decides the sealed number. A seat that
    already holds a seal is not offered again. Each successful seal raises the
    shared matching-seal count. Catalog ``quorum_move`` still seals a builtin
    campaign. ``move_id`` and ``label`` default to the shipped Seal words.
    """
    del digest
    initial, cards = _frame_cards(empty=empty)
    seal = construct(
        move_id, label,
        [
            {"op": "adjust", "resource": "sealed", "set": {
                "ref": "zone.frame", "reading": "digest",
            }},
            {"op": "adjust", "resource": "sealed_mark", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "matching_seals", "set": {
                "ref": "resource.sealed", "reading": "matching",
                "at": {"ref": "zone.frame", "reading": "digest"},
            }},
        ],
        available={"all": [
            {"calc": "gte", "of": [
                {"ref": "zone.frame", "reading": "digest"}, {"lit": 1},
            ]},
            {"calc": "eq", "of": [{"ref": "resource.sealed"}, {"lit": 0}]},
        ]},
    )
    seal["player_action"] = True
    return document(
        [seal],
        revision="m2-quorum-seal",
        resources=[
            {"id": "sealed", "label": "Sealed", "min": 0, "max": SEAL_MAX,
             "initial": 0, "owner": "personal"},
            {"id": "sealed_mark", "label": "Seal mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "matching_seals", "label": "Matching seals", "min": 0, "max": 9,
             "initial": 0, "owner": "shared"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        zones=[{"id": "frame", "initial": initial, "visibility": "public"}],
        cards=cards,
    )


pool_push_document = year_zero_push_document

def quorum_drift_document(
    *,
    ungrounded: int = 1,
    peeked: int = 0,
    max_drift: int = 3,
) -> dict:
    """Recount shared drift from the live Frame and the authored peek flag.

    Ungrounded warrants are those with no cites and not gap. A peeked Frame
    adds two. The total is written to shared ``drift``. At or over
    ``value.max_drift`` raises ``failed``; under it raises ``drift_mark``. A
    max_drift of zero, an already failed seat, or a seat that already resolved
    drift is refused. Catalog ``recount_drift`` still runs on a builtin Frame.
    No die.
    """
    ungrounded_n = int(ungrounded)
    peeked_n = int(peeked)
    max_drift_n = int(max_drift)
    initial, cards = _frame_cards(grounded=ungrounded_n == 0)
    if ungrounded_n > 1:
        initial = []
        cards = []
        for index in range(ungrounded_n):
            warrant = dict(_OPEN_WARRANT)
            warrant["id"] = f"rumour-{index + 1}"
            initial.append(warrant["id"])
            cards.append(warrant)
    steps = [
        {"op": "adjust", "resource": "drift", "set": {
            "ref": "zone.frame", "reading": "ungrounded",
        }},
    ]
    if peeked_n:
        steps.append({"op": "adjust", "resource": "drift", "amount": {"lit": 2}})
    steps.extend([
        {"op": "compare", "as": "margin", "left": {"ref": "resource.drift"},
         "right": {"ref": "value.max_drift"}},
        {"op": "set", "name": "over", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
        {"op": "branch", "when": {"ref": "over"}, "then": [
            {"op": "adjust", "resource": "failed", "amount": {"lit": 1}},
        ], "else": [
            {"op": "adjust", "resource": "drift_mark", "amount": {"lit": 1}},
        ]},
    ])
    drift = construct(
        "drift", "Recount drift",
        steps,
        available={"all": [
            {"calc": "gte", "of": [{"ref": "value.max_drift"}, {"lit": 1}]},
            {"calc": "eq", "of": [{"ref": "resource.failed"}, {"lit": 0}]},
            {"calc": "eq", "of": [{"ref": "resource.drift_mark"}, {"lit": 0}]},
        ]},
    )
    drift["player_action"] = True
    facts = ["peeked"] if peeked_n else None
    return document(
        [drift],
        revision="m2-quorum-drift",
        resources=[
            {"id": "drift", "label": "Drift", "min": 0, "max": 99,
             "initial": 0, "owner": "shared"},
            {"id": "drift_mark", "label": "Drift mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "failed", "label": "Failed", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[
            {
                "id": "ungrounded", "label": "Ungrounded", "type": "number",
                "initial": ungrounded_n,
            },
            {
                "id": "max_drift", "label": "Max drift", "type": "number",
                "initial": max_drift_n,
            },
            {
                "id": "peeked", "label": "Peeked", "type": "number",
                "initial": peeked_n,
            },
            {
                "id": "total", "label": "Total", "type": "number",
                "initial": ungrounded_n + peeked_n * 2,
            },
        ],
        zones=[{"id": "frame", "initial": initial, "visibility": "public"}],
        cards=cards,
        facts=facts,
    )


pool_push_document = year_zero_push_document

def quorum_win_document(
    *,
    digest: int | None = None,
    sealed: int = 0,
    drift: int = 0,
    max_drift: int = 3,
    peer_sealed: int | None = None,
    locked: int = 0,
    matching_seals: int = 0,
    min_seals: int = 2,
    empty: bool = False,
    grounded: bool = True,
    peeked: int = 0,
    move_id: str = "seal",
    label: str = "Seal",
) -> dict:
    """Seal the live Frame, then lock when every authored seat has sealed it.

    Lock recounts matching seals from peer digests and recounts live drift
    from ungrounded warrants plus peek. It requires this seat's seal to match
    the live digest, matching seals to meet ``value.min_seals``, recounted
    drift under ``value.max_drift``, and every Frame warrant grounded. Already
    locked, an empty seal, drift at the ceiling, or an incomplete consensus is
    refused. The other seat's locked and won stay put. Catalog pulse close
    still decides a builtin campaign. Older keyword stand-ins are accepted and
    ignored; the Frame decides.
    """
    del digest, peer_sealed
    initial, cards = _frame_cards(grounded=grounded, empty=empty)
    seal = construct(
        move_id, label,
        [
            {"op": "adjust", "resource": "sealed", "set": {
                "ref": "zone.frame", "reading": "digest",
            }},
            {"op": "adjust", "resource": "sealed_mark", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "matching_seals", "set": {
                "ref": "resource.sealed", "reading": "matching",
                "at": {"ref": "zone.frame", "reading": "digest"},
            }},
        ],
        available={"all": [
            {"calc": "gte", "of": [
                {"ref": "zone.frame", "reading": "digest"}, {"lit": 1},
            ]},
            {"calc": "eq", "of": [{"ref": "resource.sealed"}, {"lit": 0}]},
        ]},
    )
    seal["player_action"] = True
    lock = construct(
        "lock", "Lock the Frame",
        [
            {"op": "adjust", "resource": "locked", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "won", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "drift", "set": {
                "ref": "zone.frame", "reading": "ungrounded",
            }},
            {"op": "adjust", "resource": "drift", "amount": {
                "lit": int(peeked) * 2,
            }},
            {"op": "adjust", "resource": "matching_seals", "set": {
                "ref": "resource.sealed", "reading": "matching",
                "at": {"ref": "zone.frame", "reading": "digest"},
            }},
        ],
        available={"all": [
            {"calc": "gte", "of": [{"ref": "resource.sealed"}, {"lit": 1}]},
            {"calc": "eq", "of": [
                {"ref": "resource.sealed"},
                {"ref": "zone.frame", "reading": "digest"},
            ]},
            {"calc": "gte", "of": [
                {"ref": "resource.matching_seals"},
                {"ref": "value.min_seals"},
            ]},
            {"calc": "gte", "of": [
                {"ref": "resource.sealed", "reading": "matching",
                 "at": {"ref": "zone.frame", "reading": "digest"}},
                {"ref": "value.min_seals"},
            ]},
            {"calc": "lt", "of": [
                {"ref": "value.peek_drift"},
                {"ref": "value.max_drift"},
            ]},
            {"calc": "eq", "of": [
                {"ref": "zone.frame", "reading": "ungrounded"}, {"lit": 0},
            ]},
            {"calc": "eq", "of": [{"ref": "resource.locked"}, {"lit": 0}]},
        ]},
    )
    lock["player_action"] = True
    return document(
        [seal, lock],
        revision="m2-quorum-win",
        resources=[
            {"id": "sealed", "label": "Sealed", "min": 0, "max": SEAL_MAX,
             "initial": int(sealed), "owner": "personal"},
            {"id": "sealed_mark", "label": "Seal mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "matching_seals", "label": "Matching seals", "min": 0, "max": 9,
             "initial": int(matching_seals), "owner": "shared"},
            {"id": "drift", "label": "Drift", "min": 0, "max": 99,
             "initial": int(drift), "owner": "shared"},
            {"id": "locked", "label": "Locked", "min": 0, "max": 9,
             "initial": int(locked), "owner": "personal"},
            {"id": "won", "label": "Won", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[
            {
                "id": "max_drift", "label": "Max drift", "type": "number",
                "initial": int(max_drift),
            },
            {
                "id": "min_seals", "label": "Seals required", "type": "number",
                "initial": int(min_seals),
            },
            {
                "id": "peeked", "label": "Peeked", "type": "number",
                "initial": int(peeked),
            },
            {
                "id": "peek_drift", "label": "Peek drift", "type": "number",
                "initial": int(peeked) * 2,
            },
        ],
        zones=[{"id": "frame", "initial": initial, "visibility": "public"}],
        cards=cards,
    )


pool_push_document = year_zero_push_document

_LANTERN_CARDS = [
    {"id": "lantern_notes", "label": "Lantern Notes",
     "icons": {"scroll": 2, "tentacle": 1}},
    {"id": "tangled_mark", "label": "Tangled Mark",
     "icons": {"scroll": 1, "tentacle": 2}},
]


def lantern_card_document() -> dict:
    """Commit lantern notes from this seat's hand and mark the struggle.

    Each seat starts with a personal hand holding ``lantern_notes``. Playing it
    moves the card into that seat's spent pile and raises that seat's mark. A
    missing card is refused before anything moves. The opposition pile stays
    hidden from the other seats. The other seat's mark stays zero.
    """
    interpret = construct(
        "interpret", "Interpret the mark",
        [
            {"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"},
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
        ],
        available={"calc": "eq", "of": [{"ref": "resource.mark"}, {"lit": 0}]},
    )
    interpret["player_action"] = True
    return document(
        [interpret],
        revision="m2-lantern-card",
        resources=[{
            "id": "mark", "label": "Mark", "min": 0, "max": 9,
            "initial": 0, "owner": "personal",
        }],
        zones=[
            {"id": "hand", "initial": ["lantern_notes"],
             "owner": "personal", "visibility": "owner"},
            {"id": "spent", "initial": [],
             "owner": "personal", "visibility": "owner"},
            {"id": "opposition", "initial": ["tangled_mark"],
             "owner": "opposition", "visibility": "owner"},
        ],
        cards=_LANTERN_CARDS,
    )

def lantern_icons_document(*, strength: int = 2, opposition: int = 1, icon: str = "scroll") -> dict:
    """Commit lantern notes, cancel opposition icons, and mark a win.

    Strength is the authored play icon count on the committed card. Opposition
    is the sum of matching icons on the hidden opposition pile. Win when
    strength is greater, otherwise the mark stays zero. Opposition icons defend
    passively and are not consumed. A missing card is refused before the
    compare. Changing the authored icon counts changes the outcome. The other
    seat's mark stays zero.
    """
    cards = [
        {"id": "lantern_notes", "label": "Lantern Notes",
         "icons": {icon: int(strength), "tentacle": 1}},
        {"id": "tangled_mark", "label": "Tangled Mark",
         "icons": {icon: int(opposition), "tentacle": 2}},
    ]
    interpret = construct(
        "interpret", "Interpret the mark",
        [
            {"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"},
            {"op": "compare", "as": "margin",
             "left": {"ref": "card.lantern_notes", "reading": "icons",
                      "at": {"lit": icon}},
             "right": {"ref": "zone.opposition", "reading": "icons",
                       "at": {"lit": icon}}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        available={"calc": "eq", "of": [{"ref": "resource.mark"}, {"lit": 0}]},
        outputs=[
            {"name": "margin", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    interpret["player_action"] = True
    return document(
        [interpret],
        revision="m2-lantern-icons",
        resources=[{
            "id": "mark", "label": "Mark", "min": 0, "max": 9,
            "initial": 0, "owner": "personal",
        }],
        zones=[
            {"id": "hand", "initial": ["lantern_notes"],
             "owner": "personal", "visibility": "owner"},
            {"id": "spent", "initial": [],
             "owner": "personal", "visibility": "owner"},
            {"id": "opposition", "initial": ["tangled_mark"],
             "owner": "opposition", "visibility": "owner"},
        ],
        cards=cards,
    )


def _reset_seals_and_recount(*, peeked: int = 0):
    return [
        {"op": "adjust", "resource": "sealed", "set": {"lit": 0}, "target": "party"},
        {"op": "adjust", "resource": "sealed_mark", "set": {"lit": 0}, "target": "party"},
        {"op": "adjust", "resource": "matching_seals", "set": {
            "ref": "resource.sealed", "reading": "matching",
            "at": {"ref": "zone.frame", "reading": "digest"},
        }},
        {"op": "adjust", "resource": "drift", "set": {
            "ref": "zone.frame", "reading": "ungrounded",
        }},
        {"op": "adjust", "resource": "drift", "amount": {
            "lit": int(peeked) * 2,
        }},
    ]


def quorum_frame_document(
    *, empty: bool = False, peeked: int = 0, max_drift: int = 3, moves: dict | None = None,
) -> dict:
    """Propose, cite, revise, and close a pulse on authored Frame cards.

    Propose moves the authored warrant from the cache onto the Frame. Cite and
    revise rewrite that warrant's authored cites, gap, or text. Each Frame
    change clears party seals and recounts matching seals and drift. Pulse
    recounts drift and matching seals, then locks when the live win holds.
    Catalog ``quorum_move`` still proposes free text on a builtin campaign.
    ``moves`` may rename those procedure ids and labels. The default document
    keeps the shipped Propose, Cite, Revise, and Seal words.
    """
    warrant = dict(_GROUNDED_WARRANT)
    open_warrant = dict(_OPEN_WARRANT)
    cache_initial = [] if empty else [open_warrant["id"]]
    cards = [] if empty else [open_warrant, warrant]
    propose_id, propose_label = _authored_frame_move(moves, "insert_warrant", "propose", "Propose")
    cite_id, cite_label = _authored_frame_move(moves, "add_cites", "cite", "Cite")
    revise_id, revise_label = _authored_frame_move(moves, "amend_warrant", "revise", "Revise")
    seal_id, seal_label = _authored_frame_move(moves, "seal_frame", "seal", "Seal")
    propose = construct(
        propose_id, propose_label,
        [
            {"op": "move", "card": "rumour", "from": "cache", "to": "frame"},
            *_reset_seals_and_recount(peeked=peeked),
        ],
        available={"calc": "eq", "of": [
            {"ref": "zone.cache", "reading": "count"}, {"lit": 1},
        ]},
    )
    propose["player_action"] = True
    cite = construct(
        cite_id, cite_label,
        [
            {"op": "amend", "card": "rumour", "cites": ["seed-carrier"], "gap": False},
            *_reset_seals_and_recount(peeked=peeked),
        ],
        available={"calc": "eq", "of": [
            {"ref": "zone.frame", "reading": "count"}, {"lit": 1},
        ]},
    )
    cite["player_action"] = True
    revise = construct(
        revise_id, revise_label,
        [
            {"op": "amend", "card": "rumour", "text": "Carrier holds",
             "cites": ["seed-carrier"], "gap": False},
            *_reset_seals_and_recount(peeked=peeked),
        ],
        available={"calc": "eq", "of": [
            {"ref": "zone.frame", "reading": "count"}, {"lit": 1},
        ]},
    )
    revise["player_action"] = True
    seal = construct(
        seal_id, seal_label,
        [
            {"op": "adjust", "resource": "sealed", "set": {
                "ref": "zone.frame", "reading": "digest",
            }},
            {"op": "adjust", "resource": "sealed_mark", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "matching_seals", "set": {
                "ref": "resource.sealed", "reading": "matching",
                "at": {"ref": "zone.frame", "reading": "digest"},
            }},
        ],
        available={"all": [
            {"calc": "gte", "of": [
                {"ref": "zone.frame", "reading": "digest"}, {"lit": 1},
            ]},
            {"calc": "eq", "of": [{"ref": "resource.sealed"}, {"lit": 0}]},
        ]},
    )
    seal["player_action"] = True
    pulse = construct(
        "pulse", "Close pulse",
        [
            {"op": "adjust", "resource": "drift", "set": {
                "ref": "zone.frame", "reading": "ungrounded",
            }},
            {"op": "adjust", "resource": "drift", "amount": {
                "lit": int(peeked) * 2,
            }},
            {"op": "adjust", "resource": "matching_seals", "set": {
                "ref": "resource.sealed", "reading": "matching",
                "at": {"ref": "zone.frame", "reading": "digest"},
            }},
            {"op": "branch", "when": {"calc": "gte", "of": [
                {"ref": "resource.sealed", "reading": "matching",
                 "at": {"ref": "zone.frame", "reading": "digest"}},
                {"ref": "value.min_seals"},
            ]}, "then": [
                {"op": "adjust", "resource": "locked", "amount": {"lit": 1}},
                {"op": "adjust", "resource": "won", "amount": {"lit": 1}},
            ]},
        ],
        available={"calc": "eq", "of": [{"ref": "resource.locked"}, {"lit": 0}]},
    )
    pulse["player_action"] = True
    return document(
        [propose, cite, revise, seal, pulse],
        revision="m2-quorum-frame",
        resources=[
            {"id": "sealed", "label": "Sealed", "min": 0, "max": SEAL_MAX,
             "initial": 0, "owner": "personal"},
            {"id": "sealed_mark", "label": "Seal mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "matching_seals", "label": "Matching seals", "min": 0, "max": 9,
             "initial": 0, "owner": "shared"},
            {"id": "drift", "label": "Drift", "min": 0, "max": 99,
             "initial": 0, "owner": "shared"},
            {"id": "locked", "label": "Locked", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "won", "label": "Won", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[
            {"id": "max_drift", "label": "Max drift", "type": "number",
             "initial": int(max_drift)},
            {"id": "min_seals", "label": "Seals required", "type": "number",
             "initial": 2},
            {"id": "peeked", "label": "Peeked", "type": "number",
             "initial": int(peeked)},
            {"id": "peek_drift", "label": "Peek drift", "type": "number",
             "initial": int(peeked) * 2},
        ],
        zones=[
            {"id": "cache", "initial": cache_initial, "visibility": "public"},
            {"id": "frame", "initial": [], "visibility": "public"},
        ],
        cards=cards,
    )


def relay_frame_document(**kwargs) -> dict:
    """Seat Relay Compact propose, cite, revise, and pulse on the same Frame ops."""
    doc = quorum_frame_document(**kwargs)
    doc["revision"] = "m2-relay-frame"
    return doc


pool_push_document = year_zero_push_document

def ore_resolve_document(*, difficulty: int = 5, dice: int = 4) -> dict:
    """Roll a fixed pool of d10s and succeed on a matching set at the difficulty.

    Width is how many dice share a face. Height is that face. The best set whose
    height meets ``value.difficulty`` marks the pass, and the outputs keep that
    width and height. No set, or only sets under the difficulty, leave the mark
    and hit points where they started. Strike, hit location, shock, killing, and
    buying dice stay on the catalog. Penalty dice stay there for this decision.
    The other seat is not read.
    """
    resolve = construct(
        "resolve", "Resolve",
        [
            {"op": "roll", "as": "die", "count": {"lit": int(dice)}, "sides": 10,
             "mode": "sum"},
            {"op": "set", "name": "width", "type": "number", "value": {
                "read": "die", "reading": "width", "at": {"ref": "value.difficulty"},
            }},
            {"op": "set", "name": "height", "type": "number", "value": {
                "read": "die", "reading": "height", "at": {"ref": "value.difficulty"},
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "width"}, {"lit": 2}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "width", "type": "number"},
            {"name": "height", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "mark", "type": "number"},
        ],
    )
    resolve["player_action"] = True
    return document(
        [resolve],
        revision="m2-ore-resolve",
        resources=[
            {"id": "mark", "label": "Mark", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99,
             "initial": 10, "owner": "personal"},
        ],
        values=[{
            "id": "difficulty", "label": "Difficulty", "type": "number",
            "initial": int(difficulty),
        }],
    )


def bonus_die_document(*, spot: int = 25) -> dict:
    """Roll under this seat's rating with one bonus die.

    The seat rolls the units die and two tens dice. A face of 10 is the zero
    digit, and the lower tens digit is the one that helps. The percentile is
    that digit times ten, plus the units digit. Zero and zero read as 100.
    At or under the acting seat's Spot Hidden grants one found mark. A miss
    does not. The other seat's rating is not read. ``penalty_die`` keeps the
    higher tens digit instead, which is the same roll with the opposite choice.
    """
    bonus = construct(
        "bonus_die", "Bonus die", _percentile_steps("lowest"),
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "found", "type": "number"},
        ],
    )
    penalty = construct(
        "penalty_die", "Penalty die", _percentile_steps("highest"),
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "found", "type": "number"},
        ],
    )
    bonus["player_action"] = True
    penalty["player_action"] = True
    return document(
        [bonus, penalty],
        revision="m2-bonus-die",
        resources=[
            {"id": "spot", "label": "Spot Hidden", "min": 0, "max": 100,
             "initial": int(spot), "owner": "personal"},
            {"id": "shown", "label": "Shown roll", "min": 0, "max": 100,
             "initial": 0, "owner": "personal"},
            {"id": "found", "label": "Found", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
        ],
    )


def _opposed_percentile(prefix: str) -> list:
    """One tens die and one units die. Face 10 is zero. Zero and zero read as 100."""
    tens = f"{prefix}_tens"
    units = f"{prefix}_units"
    scaled = f"{prefix}_scaled"
    summed = f"{prefix}_summed"
    blank = f"{prefix}_blank"
    total = f"{prefix}_total"
    return [
        {"op": "roll", "as": tens, "count": {"lit": 1}, "sides": 10,
         "mode": "sum", "zero": 10},
        {"op": "roll", "as": units, "count": {"lit": 1}, "sides": 10,
         "mode": "sum", "zero": 10},
        {"op": "set", "name": scaled, "type": "number", "value": {
            "calc": "mul", "of": [{"read": tens, "reading": "sum"}, {"lit": 10}],
        }},
        {"op": "set", "name": summed, "type": "number", "value": {
            "calc": "add", "of": [{"ref": scaled}, {"read": units, "reading": "sum"}],
        }},
        {"op": "set", "name": blank, "type": "boolean", "value": {
            "calc": "eq", "of": [{"ref": summed}, {"lit": 0}],
        }},
        {"op": "branch", "when": {"ref": blank}, "then": [
            {"op": "set", "name": summed, "type": "number", "value": {"lit": 100}},
        ]},
        {"op": "set", "name": total, "type": "number", "value": {"ref": summed}},
    ]


def _opposed_degree(prefix: str, rating: str) -> list:
    """Rank a percentile the way ``coc.grade`` does. Higher is the better degree.

    Critical is 5, extreme 4, hard 3, regular 2, fail 1, and fumble 0. A roll
    of 1 is critical. A roll of 100 is a fumble, and so is 96 or higher when
    the rating is under 50. Those two override the bands under the rating.
    """
    total = f"{prefix}_total"
    degree = f"{prefix}_degree"
    half = f"{prefix}_half"
    fifth = f"{prefix}_fifth"
    return [
        {"op": "set", "name": half, "type": "number", "value": {
            "calc": "div", "round": "floor", "of": [{"ref": rating}, {"lit": 2}],
        }},
        {"op": "set", "name": fifth, "type": "number", "value": {
            "calc": "div", "round": "floor", "of": [{"ref": rating}, {"lit": 5}],
        }},
        {"op": "set", "name": degree, "type": "number", "value": {"lit": 1}},
        {"op": "branch", "when": {
            "calc": "lte", "of": [{"ref": total}, {"ref": rating}],
        }, "then": [
            {"op": "set", "name": degree, "type": "number", "value": {"lit": 2}},
        ]},
        {"op": "branch", "when": {"all": [
            {"calc": "gt", "of": [{"ref": half}, {"lit": 0}]},
            {"calc": "lte", "of": [{"ref": total}, {"ref": half}]},
        ]}, "then": [
            {"op": "set", "name": degree, "type": "number", "value": {"lit": 3}},
        ]},
        {"op": "branch", "when": {"all": [
            {"calc": "gt", "of": [{"ref": fifth}, {"lit": 0}]},
            {"calc": "lte", "of": [{"ref": total}, {"ref": fifth}]},
        ]}, "then": [
            {"op": "set", "name": degree, "type": "number", "value": {"lit": 4}},
        ]},
        {"op": "branch", "when": {"any": [
            {"calc": "eq", "of": [{"ref": total}, {"lit": 100}]},
            {"all": [
                {"calc": "lt", "of": [{"ref": rating}, {"lit": 50}]},
                {"calc": "gte", "of": [{"ref": total}, {"lit": 96}]},
            ]},
        ]}, "then": [
            {"op": "set", "name": degree, "type": "number", "value": {"lit": 0}},
        ]},
        {"op": "branch", "when": {
            "calc": "eq", "of": [{"ref": total}, {"lit": 1}],
        }, "then": [
            {"op": "set", "name": degree, "type": "number", "value": {"lit": 5}},
        ]},
    ]


def opposed_document() -> dict:
    """Each seat rolls a percentile, and the better degree wins.

    The acting seat rolls against their own Spot Hidden. The aimed seat rolls
    against theirs. Face 10 is the zero digit, and zero and zero read as 100.
    Critical outranks extreme, then hard, regular, fail, and fumble. The better
    degree grants one win to the acting seat. The same degree is a tie and
    grants nothing. A miss, a fail or a fumble, does not grant a win. The aimed
    seat's sheet is the opposition rating and is not otherwise changed. A tie
    of ratings, and the lower roll, stay on the catalog ``opposed`` comparison.
    """
    opposed = construct(
        "opposed", "Opposed roll",
        [
            *_opposed_percentile("ours"),
            *_opposed_degree("ours", "resource.spot"),
            *_opposed_percentile("theirs"),
            *_opposed_degree("theirs", "aim.resource.spot"),
            {"op": "compare", "as": "margin", "left": {"ref": "ours_degree"},
             "right": {"ref": "theirs_degree"}},
            {"op": "set", "name": "better", "type": "boolean", "value": {
                "calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "made", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "ours_degree"}, {"lit": 2}],
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "all": [{"ref": "better"}, {"ref": "made"}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "won", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "won", "type": "number", "value": {"ref": "resource.won"}},
            {"op": "set", "name": "total", "type": "number", "value": {"ref": "ours_total"}},
            {"op": "set", "name": "degree", "type": "number", "value": {"ref": "ours_degree"}},
            {"op": "set", "name": "opposition", "type": "number",
             "value": {"ref": "theirs_degree"}},
            {"op": "adjust", "resource": "shown", "set": {"ref": "ours_total"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "won", "type": "number"},
            {"name": "degree", "type": "number"},
            {"name": "opposition", "type": "number"},
        ],
    )
    opposed["player_action"] = True
    return document(
        [opposed],
        revision="m2-opposed",
        resources=[
            {"id": "spot", "label": "Spot Hidden", "min": 0, "max": 100,
             "initial": 0, "owner": "personal", "sheet": {"skill": OPPOSED_SKILL}},
            {"id": "shown", "label": "Shown roll", "min": 0, "max": 100,
             "initial": 0, "owner": "personal"},
            {"id": "won", "label": "Won", "min": 0, "max": 9,
             "initial": 0, "owner": "personal"},
        ],
    )


def dicebound_book() -> dict:
    """The seven table procedures, entered as rules. Not a catalog fork."""
    def rule(proc_id: str, title: str, steps: list, **procedure) -> dict:
        return {
            "id": proc_id, "kind": "rule", "title": title, "text": title,
            "procedure": {"steps": steps, **procedure},
        }

    band = _band_steps(3)
    return {
        "sheet": [
            _stat("reaction", "Reaction", 1),
            _stat("sanity", "Sanity", 10),
        ],
        "play": [
            rule("open_pool", "Open the pool", [
                {"op": "adjust", "resource": "reaction", "set": {"ref": "input.allowance"}},
                {"op": "set", "name": "allowance", "type": "number", "value": {"ref": "input.allowance"}},
            ], inputs=[{"name": "allowance", "type": "number"}],
               outputs=[{"name": "allowance", "type": "number"}]),
            rule("check", "Check", [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
                {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "sum"}},
                {"op": "set", "name": "dc", "type": "number", "value": {"lit": 12}},
                *band,
            ], outputs=[
                {"name": "total", "type": "number"},
                {"name": "margin", "type": "number"},
                {"name": "band", "type": "number"},
            ]),
            rule("gate", "Gate", [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
                {"op": "set", "name": "total", "type": "number", "value": {
                    "calc": "add", "of": [{"read": "die", "reading": "sum"}, {"ref": "input.proficiency"}],
                }},
                {"op": "set", "name": "dc", "type": "number", "value": {"ref": "input.dc"}},
                *band,
            ], inputs=[
                {"name": "proficiency", "type": "number"},
                {"name": "dc", "type": "number"},
            ], outputs=[
                {"name": "total", "type": "number"},
                {"name": "margin", "type": "number"},
                {"name": "band", "type": "number"},
            ]),
            rule("attack", "Attack", [
                {"op": "set", "name": "damage", "type": "number", "value": {"lit": 2}},
            ], outputs=[{"name": "damage", "type": "number"}]),
            rule("boss_attack", "Boss attack", [
                {"op": "set", "name": "damage", "type": "number", "value": {"lit": 3}},
            ], outputs=[{"name": "damage", "type": "number"}]),
            rule("counter", "Counter", [
                {"op": "adjust", "resource": "reaction", "amount": {"lit": -1}},
                {"op": "set", "name": "answered", "type": "number", "value": {"lit": 1}},
            ], outputs=[{"name": "answered", "type": "number"}]),
            rule("sanity_toll", "Sanity toll", [
                {"op": "adjust", "resource": "sanity", "amount": {"lit": -1}},
                {"op": "set", "name": "sanity", "type": "number", "value": {"ref": "resource.sanity"}},
            ], outputs=[{"name": "sanity", "type": "number"}]),
        ],
    }


def _stat(ident: str, name: str, default: int) -> dict:
    return {
        "id": ident, "kind": "stats", "title": name,
        "fields": [{
            "name": name, "type": "number", "owner": "personal",
            "default": default, "min": 0, "max": 20, "readers": [],
        }],
    }


def deck_book(*, cost: int) -> dict:
    return {
        "sheet": [_stat("coin", "Coin", 2)],
        "play": [{
            "id": "buy", "kind": "rule", "title": "Buy",
            "text": "Pay the market and take the card.",
            "zones": [
                {"id": "deck", "initial": [{"id": "c1"}, {"id": "c2"}]},
                {"id": "discard", "initial": []},
                {"id": "market", "initial": [{"id": "m1"}]},
                {"id": "hand", "initial": []},
            ],
            "procedure": {
                "cost": [{"resource": "coin", "amount": int(cost)}],
                "outputs": [{"name": "bought", "type": "number"}],
                "steps": [
                    {"op": "move", "card": "m1", "from": "market", "to": "hand"},
                    {"op": "draw", "from": "deck", "to": "hand", "count": 1, "reshuffle_from": "discard"},
                    {"op": "set", "name": "bought", "type": "number", "value": {"lit": 1}},
                ],
            },
        }],
    }
