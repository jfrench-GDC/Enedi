"""Three original books for the cross-system cases: dice, a deck, and a joint crossing.

Each names its own balances, cards and actions. ``PARTS`` maps the shared part
names a case uses onto one book's words, so a case cannot lean on a spelling.
"""

from __future__ import annotations

from dmcore.procedures import construct
from tests._m2_projects import action, adjust, book, branch, calc, lit, ref, resource, roll, total

SECRET = "a-hidden-thing"

PARTS = {
    "shoals": {
        "work": "sound-depth", "reward": "marks", "onward": "chart-course", "charted": "charts",
        "train": "etch-dice", "skill": "eye", "points": "etching", "gather": "cast-dice", "sign": "Tide",
        "spend": "read-swell", "harm": "leaks", "press": "ride-squall", "respond": "bail", "guard": "buckets",
        "tool": "storm-lamp", "bag": "locker", "stand": "mast", "place": "hang-lamp", "light": "lamplight",
        "watch": "watch-reef", "seen": "sightings", "wait": "drift", "clock": "hours", "bell": "low-tide",
        "after": "cross-bar", "hurt": "strain-wrist", "cure": "bind-wrist", "wound": "strained",
        "learn": "question-pilot", "clue": "clues", "use": "take-passage", "used": "passages",
        "helper": "gain-heading", "stock": "headings", "by_tool": "sight-by-lamp", "by_symbol": "throw-bones",
        "by_crew": "haul-together", "shared": "rope", "omen": "gull",
    },
    "almanac": {
        "work": "survey-hand", "reward": "pages", "onward": "bind-volume", "charted": "volumes",
        "train": "annotate", "skill": "wit", "points": "margins", "gather": "consult-notes", "sign": "Ink",
        "spend": "cite-source", "harm": "errata", "press": "face-critic", "respond": "rebut", "guard": "notes",
        "tool": "reading-glass", "bag": "satchel", "stand": "desk", "place": "set-glass", "light": "clarity",
        "watch": "read-margin", "seen": "readings", "wait": "copy-out", "clock": "candles", "bell": "library-shuts",
        "after": "leave-by-night", "hurt": "blot-hand", "cure": "clean-hand", "wound": "blotted",
        "learn": "search-index", "clue": "slips", "use": "open-vault", "used": "vaults",
        "helper": "earn-credit", "stock": "credit", "by_tool": "study-closely", "by_symbol": "cut-the-deck",
        "by_crew": "share-shelf", "shared": "shelf", "omen": "moth",
    },
    "causeway": {
        "work": "lay-stone", "reward": "spans", "onward": "walk-over", "charted": "crossings",
        "train": "drill-crew", "skill": "brawn", "points": "drills", "gather": "muster", "sign": "Heave",
        "spend": "shift-block", "harm": "slips", "press": "meet-flood", "respond": "brace-wall", "guard": "props",
        "tool": "signal-fire", "bag": "cart", "stand": "tower", "place": "raise-fire", "light": "signal",
        "watch": "answer-signal", "seen": "answers", "wait": "rest-crew", "clock": "watches", "bell": "river-rises",
        "after": "ford-river", "hurt": "crush-hand", "cure": "splint-hand", "wound": "crushed",
        "learn": "ask-ferryman", "clue": "tales", "use": "find-ford", "used": "fords",
        "helper": "add-timber", "stock": "timber", "by_tool": "work-by-fire", "by_symbol": "draw-lots",
        "by_crew": "pull-together", "shared": "pull", "omen": "heron",
    },
}

SCENE = {
    "facts": [{"id": SECRET, "text": "The old ford lies under the second arch.", "known_by": []}],
    "journal": [{"id": SECRET, "title": "The old ford", "text": "The old ford lies under the second arch.",
                 "unlock": {"on": "learn", "fact": SECRET}}],
}


def _core(name, n, difficulty):
    """The part each kind of game does its own way: throw, survey a hand, or build together."""
    if name == "shoals":
        return [action(n["work"], [
            roll(against=lit(difficulty)),
            branch(calc("gte", total("die", "margin"), 0), [adjust(n["reward"], 1)]),
        ])], [], []
    if name == "almanac":
        stars = {"ref": "zone.hand", "reading": "icons", "at": lit("star")}
        return [
            action("draw-card", [{"op": "draw", "from": "stack", "to": "hand", "count": 1}]),
            action(n["work"], [branch(calc("gte", stars, difficulty), [adjust(n["reward"], 1)])]),
        ], [{"id": "stack", "initial": ["comet", "comet", "lull"]}, {"id": "hand", "initial": []}], [
            {"id": "comet", "label": "Comet", "icons": {"star": 2}},
            {"id": "lull", "label": "Lull", "icons": {}},
        ]
    return [action(n["work"], [
        {"op": "advance", "track": "stones", "amount": lit(1)},
        branch(calc("eq", ref("track.stones"), difficulty), [adjust(n["reward"], 1)]),
    ])], [], []


def project(name, *, difficulty=4, allowance=1, duration=1, trained=2, helper_gain=1, **drop):
    """One whole book. Every keyword is a choice its author makes in Studio."""
    n = PARTS[name]
    shared = "shared" if name != "shoals" else "personal"
    core, zones, cards = _core(name, n, difficulty)
    helper = construct(n["helper"], "Gain", [adjust(n["stock"], helper_gain)])
    call = {"op": "call", "procedure": n["helper"]}
    face = {"op": "face", "resource": n["skill"], "die": "knuckle", "attribute": n["sign"]}
    check = [roll(against=lit(4)), branch(calc("gte", total("die", "margin"), 0), [adjust(n["seen"], 1)])]
    rows = core + [
        action(n["onward"], [adjust(n["charted"], 1)], available=calc("gte", ref("resource." + n["reward"]), 1)),
        # CP-02
        action(n["train"], [{**face, "index": index} for index in range(2)],
               cost=[{"resource": n["points"], "amount": 2}]),
        action(n["gather"], [{"op": "pool"}]),
        action(n["spend"], [{"op": "strike", "attribute": n["sign"], "damage": 1, "ac": 10, "sides": 20,
                             "cost": 1, "auto_hit": 20, "auto_miss": 1}]),
        # CP-03
        action(n["press"], [adjust(n["harm"], 2),
                            {"op": "wait", "kind": "reaction", "procedure": n["respond"], "optional": True,
                             "prompt": "Respond?"}]),
        construct(n["respond"], "Respond", [adjust(n["harm"], -2)], cost=[{"resource": n["guard"], "amount": 1}]),
        # CP-04
        action(n["place"], [{"op": "move", "card": n["tool"], "from": n["bag"], "to": n["stand"]},
                            {"op": "advance", "track": n["light"], "amount": lit(1)}]),
        action(n["watch"], check, available=calc("gte", ref("track." + n["light"]), 1)),
        # CP-05
        action(n["wait"], [{"op": "advance", "track": n["clock"], "amount": lit(duration)}]),
        action(n["after"], [adjust(n["charted"], 1)], available=calc("gte", ref("track." + n["clock"]), 2)),
        # CP-06
        action(n["hurt"], [{"op": "condition", "id": n["wound"], "target": "self"}]),
        action(n["cure"], [{"op": "condition", "id": n["wound"], "target": "self", "remove": True}]),
        # CP-07
        action(n["learn"], [{"op": "emit", "event": "learn", "for": "scenario", "payload": {"fact": SECRET}},
                            adjust(n["clue"], 1)]),
        action(n["use"], [adjust(n["used"], 1)], available={"fact": SECRET}),
        # CP-08
        helper,
        action(n["by_tool"], [call], available=calc("gte", ref("track." + n["light"]), 1)),
        action(n["by_symbol"], [
            roll("lot", instrument="lots"),
            branch(calc("gte", {"read": "lot", "reading": "symbols", "at": lit(n["omen"])}, 1), [call]),
        ]),
        action(n["by_crew"], [
            {"op": "advance", "track": n["shared"], "amount": lit(1)},
            branch(calc("eq", ref("track." + n["shared"]), 2), [call]),
        ]),
    ]
    tracks = [{"id": ident, "label": ident.capitalize(), "min": 0, "max": 9, "initial": 0}
              for ident in (n["light"], n["clock"], n["shared"], "stones")]
    balances = [
        resource(n["reward"], 0, owner=shared), resource(n["charted"], 0), resource(n["skill"], 0),
        resource(n["points"], trained), resource(n["harm"], 0), resource(n["guard"], allowance),
        resource(n["seen"], 0), resource(n["clue"], 0), resource(n["used"], 0), resource(n["stock"], 0),
    ]
    parts = {
        "resources": [row for row in balances if row["id"] != drop.get("without_balance")],
        "tracks": tracks,
        "zones": [*zones, {"id": n["bag"], "initial": [n["tool"]]}, {"id": n["stand"], "initial": []}],
        "cards": [*cards, {"id": n["tool"], "label": "Tool"}],
        "dice": [{"id": "knuckle", "cap": 1, "faces": [{}, {}]}],
        "instruments": [{"id": "lots", "label": "Lots", "faces": [
            {"value": {"symbol": n["omen"]}, "weight": 1}, {"value": "blank", "weight": 1}]}],
        "conditions": [{"id": n["wound"], "label": "Hurt", "modifiers": [{"target": n["watch"], "delta": -2}]}],
        "events": [{"id": n["bell"], "for": "narrative", "when": {"track": n["clock"], "at": 2}}],
    }
    return book(name, [row for row in rows if row["id"] != drop.get("without_action")], **parts)
