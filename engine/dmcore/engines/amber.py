"""Amber Diceless: no dice. Higher rank wins unless the footing changes.

Ranks are auctioned at creation — first beats everyone below in that attribute.
Endurance decides a long contest. The lower rank wins only by changing the
attribute tested, getting help, cheating, or leaving.

Party YAML keys: ``ranks`` (or ``attributes``) for Psyche / Strength /
Endurance / Warfare; optional ``powers`` (list or text); optional ``stuff``
(int — positive good stuff, negative bad stuff).

Deferred (not runnable procedures):
- powers purchase / Pattern·Logrus·Trump·Shape Shifting fiction — point buy
  and narrative, not a rank compare.
- advancement between stories — points spent without knowing the new rank;
  no runtime auction helper.
"""
from __future__ import annotations

from .common import Outcome

ATTRIBUTES = ("Psyche", "Strength", "Endurance", "Warfare")
FOOTING_TACTICS = ("attribute", "help", "cheat", "leave")


def compare(a_rank: int, b_rank: int, *, attribute: str = "Warfare",
            footing_changed: bool = False) -> Outcome:
    """Lower number is better (1st rank beats 2nd). ``0`` means unranked / human."""
    a_rank = int(a_rank)
    b_rank = int(b_rank)
    attribute = attribute if attribute in ATTRIBUTES else "Warfare"
    if footing_changed:
        # Story override: the declared underdog (a) seizes a different footing.
        winner = "a"
        level = "footing"
        success = True
    elif a_rank <= 0 and b_rank <= 0:
        winner = "tie"
        level = "tie"
        success = True
    elif a_rank <= 0:
        winner = "b"
        level = "outranked"
        success = False
    elif b_rank <= 0:
        winner = "a"
        level = "outrank"
        success = True
    elif a_rank == b_rank:
        winner = "tie"
        level = "tie"
        success = True
    elif a_rank < b_rank:
        winner = "a"
        level = "outrank"
        success = True
    else:
        winner = "b"
        level = "outranked"
        success = False
    margin = (b_rank or 99) - (a_rank or 99)
    return Outcome(
        success=success, natural=a_rank, total=a_rank, modifier=b_rank,
        difficulty=attribute, level=level, margin=margin,
        detail={
            "attribute": attribute, "a_rank": a_rank, "b_rank": b_rank,
            "winner": winner, "footing_changed": footing_changed,
        },
    )


def footing(a_rank: int, b_rank: int, *, attribute: str = "Warfare",
            tactic: str = "attribute") -> Outcome:
    """Lower rank changes the footing, then the contest is re-read.

    ``tactic`` is one of attribute / help / cheat / leave (book reading).
    Leave ends the exchange without winning it; other tactics re-compare ranks
    on the newly tested footing (caller supplies ranks for that attribute).
    """
    attribute = attribute if attribute in ATTRIBUTES else "Warfare"
    tactic = str(tactic or "attribute").strip().lower()
    if tactic not in FOOTING_TACTICS:
        tactic = "attribute"
    if tactic == "leave":
        return Outcome(
            success=True, natural=a_rank, total=a_rank, modifier=b_rank,
            difficulty=attribute, level="leave", margin=0,
            detail={
                "attribute": attribute, "a_rank": int(a_rank), "b_rank": int(b_rank),
                "winner": "none", "footing_changed": True, "tactic": tactic,
            },
        )
    out = compare(a_rank, b_rank, attribute=attribute, footing_changed=False)
    detail = dict(out.detail)
    detail["footing_changed"] = True
    detail["tactic"] = tactic
    level = "footing" if out.level in ("outrank", "outranked", "tie") else out.level
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty=out.difficulty, level=level,
        margin=out.margin, detail=detail,
    )


def endurance_duration(a_rank: int, b_rank: int) -> Outcome:
    """Endurance decides a long contest — who keeps going longer.

    Better (lower) Endurance outlasts. Used for prolonged fights and for how
    long a wounded character stays in the scene (wounds are described, not
    counted).
    """
    out = compare(a_rank, b_rank, attribute="Endurance", footing_changed=False)
    if out.detail.get("winner") == "tie":
        level = "matched"
    elif out.success:
        level = "lasts"
    else:
        level = "falters"
    detail = dict(out.detail)
    detail["duration"] = level
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty="Endurance", level=level,
        margin=out.margin, detail=detail,
    )


def stuff_note(stuff: int) -> Outcome:
    """Leftover creation points become good or bad stuff — luck as the GM plays it.

    Positive ``stuff`` leans good; negative leans bad; zero is neutral. Returns a
    GM note Outcome (always ``success``) rather than a contest result.
    """
    stuff = int(stuff)
    if stuff > 0:
        lean = "good"
        note = "Good stuff: lean luck and coincidence toward this character."
    elif stuff < 0:
        lean = "bad"
        note = "Bad stuff: lean luck and coincidence against this character."
    else:
        lean = "neutral"
        note = "No stuff: no luck lean either way."
    return Outcome(
        success=True, natural=stuff, total=stuff, modifier=0,
        difficulty="stuff", level=lean, margin=stuff,
        detail={"stuff": stuff, "lean": lean, "note": note},
    )
