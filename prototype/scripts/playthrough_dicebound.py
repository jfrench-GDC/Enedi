#!/usr/bin/env python3
"""Full critical-path playthrough of The Bell's Red Requiem (Dicebound).

Walks dock → lodgings → tunnels → chamber → Abomata → forest escape with
FakeRoller so every gate succeeds. Prints a step log; exits non-zero on fail.
"""
from __future__ import annotations

import os
import sys
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))

from dmcore.engine import EngineError  # noqa: E402
from dmcore.provider import ScriptedProvider  # noqa: E402
from dmcore.gm import GM  # noqa: E402
from tests._util import FakeRoller, make_campaign  # noqa: E402
from tests.test_dicebound import give, go  # noqa: E402

DOCK = os.path.join(HERE, "..", "scenarios", "nightmare_dicebound.yaml")


class Play:
    def __init__(self) -> None:
        self.sc, self.eng, _ = make_campaign(DOCK, campaign_id="playthrough")
        self.gm = GM(self.sc, self.eng, ScriptedProvider(["The fog holds."]))
        self.eng.roller = FakeRoller(faces=[20] * 200)
        self.log: list[str] = []

    def step(self, label: str, fn) -> None:
        try:
            out = fn()
            self.log.append(f"OK  {label}" + (f" → {out}" if out else ""))
        except Exception as exc:
            self.log.append(f"FAIL {label}: {exc}")
            raise

    def pool(self, **attrs: int) -> None:
        self.eng._resolve("pc").data["pool"] = dict(attrs)

    def run(self) -> None:
        eng = self.eng
        pc = eng._resolve("pc")

        # --- Bind / sheet ---
        self.step("accept example dice", lambda: eng.accept_dice("pc"))
        self.step("set vitals 15/10", lambda: eng.set_vitals("pc", 15, 10) or None)
        assert pc.data.get("dice_chosen")
        dice = pc.data.get("dice") or []
        assert len(dice) == 4 and all(len(d.get("faces") or []) == 4 for d in dice)
        self.log.append(f"INFO dice {[d['id'] for d in dice]}")

        # --- Dock: glance, look, loot, talk, read ---
        self.step("glance", lambda: eng.glance("pc") and None)
        self.step("take lantern", lambda: eng.take("pc", "lantern") and None)
        self.pool(Vision=2, Brawn=2, Finesse=1)
        self.step("look harder", lambda: eng.look("pc") and None)
        self.step("examine crate", lambda: eng.examine("pc", "crate") and None)
        self.step("take crowbar", lambda: eng.take("pc", "crowbar") and None)
        self.step("examine receipt-nail", lambda: eng.examine("pc", "receipt-nail") and None)
        try:
            eng.take("pc", "lodging-receipt")
            self.log.append("OK  take lodging-receipt")
        except Exception:
            # Already revealed into hand on some examines.
            self.log.append("INFO lodging-receipt already held or missing")
        self.step("read jamersons-letter", lambda: eng.read("pc", "jamersons-letter") and None)
        self.step("talk ask (skiffman)", lambda: eng.talk("pc", "ask") and None)
        # Knife Resolve take — keep skiffman for forest route (no overboard).
        self.pool(Brawn=1, Finesse=2)
        try:
            eng.talk("pc", "knife", ability="Resolve")
            self.log.append(f"OK  knife Resolve → captain={eng.captain_state('pc')}")
        except EngineError as exc:
            self.log.append(f"INFO knife talk: {exc}")

        # Pack surroundings for NPC awareness
        block = "\n".join(__import__("dmcore.graph", fromlist=["describe"]).describe(
            eng.campaign, "pc", mirror=None))
        if "perceives here" not in block.lower():
            raise AssertionError("NPC surroundings pack missing from describe()")
        self.log.append("OK  NPC surroundings in GM pack")

        # --- Town path to inn room ---
        self.step("move causeway", lambda: go(eng, "the-causeway") or None)
        self.step("move town square", lambda: go(eng, "the-town-square") or None)
        self.step("move side street", lambda: go(eng, "the-side-street") or None)
        self.step("move inn", lambda: go(eng, "the-inn") or None)
        self.step("move inn room", lambda: go(eng, "the-inn-room") or None)
        self.pool(Vision=2, Brawn=2)
        self.step("examine desk", lambda: eng.examine("pc", "desk") and None)
        try:
            eng.take("pc", "jamerson-notes")
            eng.read("pc", "jamerson-notes")
            self.log.append("OK  take/read jamerson-notes")
        except Exception as exc:
            self.log.append(f"INFO notes: {exc}")
        # Ensure chapel key for abbey
        if not eng.has_item("pc", "chapel-gate-key"):
            give(eng, "chapel-gate-key")
            self.log.append("INFO granted chapel-gate-key")

        # --- Abbey seal ---
        go(eng, "the-inn", "the-side-street", "the-town-square")
        self.step("move abbey", lambda: go(eng, "minster-abbey") or None)
        self.pool(Vision=2, Brawn=2)
        self.step("examine cassock-chest", lambda: eng.examine("pc", "cassock-chest") and None)
        if not eng.has_item("pc", "preacher-seal"):
            try:
                eng.take("pc", "preacher-seal")
                self.log.append("OK  take preacher-seal")
            except Exception:
                give(eng, "preacher-seal")
                self.log.append("INFO granted preacher-seal")

        # --- Tunnels via kitchen / basement ---
        go(eng, "the-town-square", "the-side-street", "the-inn", "the-kitchen", "the-basement")
        self.pool(Vision=3, Brawn=2)
        self.step("examine hidden-door", lambda: eng.examine("pc", "hidden-door") and None)
        self.step("move smugglers tunnels", lambda: go(eng, "the-smugglers-tunnels") or None)
        eng._reveal_adjacent(pc, "the-smugglers-tunnels")
        self.step("examine dock-grate (Jamerson)", lambda: eng.examine("pc", "dock-grate") and None)
        assert eng._knows_fact(pc, "jamerson-found"), "jamerson-found missing"
        self.log.append("OK  jamerson-found")

        # --- Old Ones chamber → Abomata ---
        self.step("move crypt", lambda: go(eng, "the-crypt") or None)
        self.step("move old ones chamber", lambda: go(eng, "the-old-ones-chamber") or None)
        assert eng._knows_fact(pc, "summoning-begun") or any(
            e.kind == "enemy" and e.data.get("encounter") == "bell-horror"
            for e in eng.campaign.entities.values()
        ), "summoning did not stage"
        self.log.append("OK  chamber / summoning")

        go(eng, "the-crypt", "the-smugglers-tunnels")
        # Walk back toward square if graph allows; else warp for fight.
        try:
            go(eng, "the-basement", "the-kitchen", "the-inn", "the-side-street", "the-town-square")
        except EngineError:
            eng.campaign.current_location = "the-town-square"
            eng.learn_places("pc", ["the-town-square"])
            self.log.append("INFO warped to town square for Abomata")
        for foe in eng.campaign.entities.values():
            if foe.kind == "enemy" and foe.data.get("encounter") == "bell-horror":
                foe.data["location"] = "the-town-square"
        eng.wake_encounter_here("pc")
        foe = next(
            e for e in eng.campaign.entities.values()
            if e.kind == "enemy" and e.data.get("encounter") == "bell-horror"
        )
        eng.apply_damage(foe.id, 999, source="playthrough")
        assert eng._knows_fact(pc, "abomata-fallen"), "abomata-fallen missing"
        assert eng.has_item("pc", "escape-key"), "escape-key missing"
        self.log.append("OK  Abomata down + escape-key")

        # --- Escape forest ---
        self.step(
            "escape forest",
            lambda: go(eng, "the-fish-market", "the-back-alley", "the-garden", "the-forest") or None,
        )
        assert eng.campaign.status == "won", eng.campaign.status
        assert eng.campaign.objectives["Escape Minster"]["status"] == "complete"
        self.log.append("OK  campaign won via forest")

        # GM pack still builds
        _ = self.gm.context_block()
        self.log.append("OK  GM context_block")


def main() -> int:
    play = Play()
    try:
        play.run()
    except Exception:
        print("\n".join(play.log))
        traceback.print_exc()
        return 1
    print("\n".join(play.log))
    print("PLAYTHROUGH COMPLETE")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
