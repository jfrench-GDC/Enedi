"""Live playthrough of The Dock (dicebound) — a narrated, deterministic transcript.

This is the 'run it so I can see what's going on' slice. It drives the *real* action
interpreter (the same one a human-GM's typed @-commands and an AI's fenced-JSON both
feed through), with the dice fixed by a FakeRoller so the transcript is reproducible.

Watch for the headline property at the end: a play the pool *cannot* afford is rejected,
and the world (the source of truth) does not move.

    python -m scripts.play_the_dock
"""
from __future__ import annotations

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from dmcore.dice import Roller
from dmcore.engine import Engine
from dmcore.scenario import load_scenario
from dmcore.session import Session
from dmcore.state import StateStore
from tests._util import FakeRoller

SCENARIO = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                        "scenarios", "nightmare_dicebound.yaml")

# A prescribed dice sequence so the story lands. Each round rolls the two dice (2
# faces); a gated ability then rolls its d20 (1 face). See test_dicebound for the math:
#   round 1 [1,1] -> Brawn 3 + Finesse 1; pry spends Brawn 1
#   round 2 [4,1] -> Vision 1 + Finesse 1; decipher's d20 [15] vs DC 14 (fog +2) -> hit
#   round 3 [1,1] -> Brawn 3 + Finesse 1; hard_stab's d20 [16] vs DC 15 (cut +1) -> hit
SEQUENCE = [1, 1, 4, 1, 15, 1, 1, 16]


def hr(title: str) -> None:
    print("\n" + "─" * 68 + f"\n  {title}\n" + "─" * 68)


def pool_of(engine: Engine, who: str = "pc") -> dict:
    return engine._resolve(who).data.get("pool", {})


def main() -> int:
    sc = load_scenario(SCENARIO)
    issues = sc.validate()
    hr("SCENARIO VALIDATION")
    if issues:
        print(f"{len(issues)} issue(s):")
        for i in issues:
            print(f"  - {i}")
    else:
        print(f"'{sc.id}' is play-ready — {len(sc.npcs)} NPC, {len(sc.locations)} "
              f"locations, {len(sc.encounters)} encounter, {len(sc.items)} cards.")

    # Build the world through the engine (the source of truth), dice fixed for replay.
    store = StateStore(":memory:")
    campaign = sc.build_campaign("dock-demo")
    store.create_campaign(campaign)
    engine = Engine(campaign, store=store, roller=FakeRoller(faces=list(SEQUENCE)))
    session = Session(sc, engine, manual=True)

    hr("THE DOCK — OPENING")
    print(session.intro())

    beats = [
        ("narrate", "My hands are empty. I take the knife from the boat, the crowbar from "
                     "beside the crate, and the lantern off its post."),
        ("cmd", "@take knife"),
        ("cmd", "@take crowbar"),
        ("cmd", "@take lantern"),
        ("narrate", "The fog dims everything. I roll my two dice to see what this round "
                     "lets me do."),
        ("cmd", "@round"),
        ("narrate", "The iron die shows Brawn; the glass die shows Finesse. I have a little "
                     "of both. The barrel's lid looks forced — I'll pry it with the crowbar."),
        ("cmd", "@use crowbar pry"),
        ("narrate", "Something shifts in the mist. I roll again. The fog is thick here — "
                     "the GM says it bends any Vision check — but I spend a Vision and try "
                     "to read the symbol with the lantern."),
        ("cmd", "@round"),
        ("cmd", "@use lantern decipher"),
        ("narrate", "The marauder steps from the fog, and its hide turns the blade. The cut "
                     "is resisted, so the GM raises the DC; I spend Finesse and Brawn and "
                     "drive the knife in anyway."),
        ("cmd", "@round"),
        ("cmd", "@use knife hard_stab night marauder"),
        ("narrate", "I'm out of Finesse — but I try one more quick slash anyway."),
        ("cmd", "@use knife quick_slash night marauder"),
    ]

    for kind, text in beats:
        if kind == "narrate":
            print(f"\n  {text}")
            continue
        tr = session.turn(text)
        print(f"\n  >>> {text}            [player commits this action]")
        for r in tr.results:
            print(f"      engine · {r.get('kind','?')}: {json.dumps(r, default=str)}")
        for r in tr.rejections:
            print(f"      engine · REJECTED (world unchanged): {r['reason']}")

    hr("FINAL STATE — THE SOURCE OF TRUTH")
    print(json.dumps(engine.view(), indent=2, default=str))

    # A final, explicit proof of the property: the unaffordable quick-slash changed nothing.
    hr("PROOF — A PLAY YOU CAN'T AFFORD MOVES THE WORLD NOT AT ALL")
    import copy
    snap = copy.deepcopy(campaign.state_signature())
    engine.roller = FakeRoller(faces=[])
    try:
        engine.use_ability("pc", "knife", "quick_slash", target="night marauder")
    except Exception as e:
        print(f"  rejected: {e.__class__.__name__} — {e}")
    print(f"  world moved? {'YES (BUG!)' if campaign.state_signature() != snap else 'NO — identical'}")
    store.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
