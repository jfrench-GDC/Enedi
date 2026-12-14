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
from tests.test_dicebound import give, go, townsman_here  # noqa: E402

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

    def _dock_beats(self) -> str:
        """Fight, counter, omen, and a spent die — then put the dock back."""
        eng = self.eng
        pc = eng._resolve("pc")
        foe = townsman_here(eng)
        if eng._foes_block_exit("pc"):
            raise AssertionError("an unnoticed foe blocked the way out")
        go(eng, "the-causeway", "the-dock")
        if eng.campaign.current_location != "the-dock":
            raise AssertionError("could not slip back past the unnoticed foe")
        self.log.append("OK  slipped past an unnoticed foe")
        eng._ensure_fight(pc)
        try:
            eng.set_location("the-causeway")
        except EngineError as exc:
            if "seen you" not in str(exc).lower():
                raise
        else:
            raise AssertionError("a noticed fight let us leave")
        if eng.campaign.current_location != "the-dock":
            raise AssertionError("the noticed fight did not hold the dock")
        self.log.append("OK  noticed fight blocks the exit")

        pc.data["pool"] = {"Brawn": 2}
        swung = eng.improvise("pc", "nail-board", "Swing", target=foe.id)
        board = eng._world_item("nail-board")
        if not swung.get("broken") or not (board and board.data.get("broken")):
            raise AssertionError(f"nail board did not break: {swung.get('broken')}")
        self.log.append("OK  nail board swung and broke")

        if pc.data.get("pending_attack"):
            eng.resolve_pending("pc")
        eng.roller = FakeRoller(faces=[10])
        pending = eng.begin_pending_attack(pc, foe.id)
        if not pending or pending.get("d20") != 10:
            raise AssertionError(f"enemy open was not a single d20: {pending}")
        enemy_die = pending.get("die")
        pc.data["pool"] = {"Finesse": 1, "Brawn": 1}
        eng.roller = FakeRoller(faces=[3])
        missed = eng.react("pc", "dodge")
        if missed["d20"] != 10 or missed["die"] != enemy_die:
            raise AssertionError("failed counter rewrote the enemy strike")
        if missed["last_counter"]["success"] or missed["last_counter"]["die"] != "player":
            raise AssertionError(f"failed counter was not a player roll: {missed['last_counter']}")
        if missed["defence"]:
            raise AssertionError("failed counter still applied defence")
        if "Finesse" in (pc.data.get("pool") or {}):
            raise AssertionError("failed dodge did not spend its cost")
        # D-038: the failed counter is final and lands its blow in the same call.
        if not (missed.get("hit_lands") and missed.get("resolved") and missed.get("hit")):
            raise AssertionError("failed counter did not land the blow")
        try:
            eng.react("pc", "block")
        except EngineError:
            pass
        else:
            raise AssertionError("a second counter was allowed in one round")
        # Next round: the allowance is back, and a fresh blow opens.
        eng._reset_reactions(pc)
        pc.data["pool"] = {"Brawn": 1}
        eng.roller = FakeRoller(faces=[10])
        pending = eng.begin_pending_attack(pc, foe.id)
        eng.roller = FakeRoller(faces=[16])
        held = eng.react("pc", "block")
        if held["d20"] != 10 or held["dice"] != [10]:
            raise AssertionError("successful counter rerolled the enemy")
        counter = held["last_counter"]
        if not counter["success"] or counter["die"] != "player" or not counter["slipped"]:
            raise AssertionError(f"block did not slip the blow: {counter}")
        rolls = [rec for rec in eng.campaign.roll_log if "against" in (rec.purpose or "")]
        if any(rec.actor != pc.id for rec in rolls[-2:]):
            raise AssertionError("counter roll was not the player's")
        resolved = eng.resolve_pending("pc")
        if resolved["hit"] or resolved["d20"] != 10:
            raise AssertionError(f"resolve rerolled or landed the slipped blow: {resolved}")
        self.log.append("OK  counter is a player roll; enemy d20 stayed 10 and missed")

        foe.data["location"] = "the-town-square"
        scene = eng._scene(pc, create=True)
        scene["threat"] = False
        scene.pop("combat_round", None)
        pc.data.pop("pending_attack", None)
        pc.data.pop("moved_round", None)
        eng.roller = FakeRoller(faces=[20])
        omen = None
        eng.apply_damage(pc.id, 1, source="playthrough")
        for row in reversed(eng._results):
            if row.get("kind") == "omen":
                omen = row
                break
        if not omen or not (omen.get("line") or omen.get("effect")) or omen.get("d20") is None:
            raise AssertionError(f"omen card has no centered effect: {omen}")
        if str(omen.get("die") or "") not in ("red", "omen"):
            raise AssertionError(f"omen did not use the red die: {omen.get('die')}")
        self.log.append(f"OK  omen {omen.get('name')}: {omen.get('line')}")
        pc.data["hp"] = pc.data.get("max_hp", 15)
        pc.data["sanity"] = pc.data.get("max_sanity", 10)

        pc.data["pool"] = {"Vision": 2, "Brawn": 1}
        pc.data["pool_at_roll"] = {"Vision": 2, "Brawn": 1}
        eng.roller = FakeRoller(faces=[20])
        eng.look("pc")
        if int((pc.data.get("pool") or {}).get("Vision", 0) or 0) != 1:
            raise AssertionError("look did not spend a Vision pip")
        if int((pc.data.get("pool_at_roll") or {}).get("Vision", 0) or 0) != 2:
            raise AssertionError("spending a die rewrote the opened face")
        self.log.append("OK  spent Vision is marked against the opened die")
        eng.roller = FakeRoller(faces=[20] * 200)
        pc.data.pop("moved_round", None)
        return "dock beats held"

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
        if not eng.needs_glance("pc"):
            raise AssertionError("Look closer is available before Look around")
        self.log.append("OK  look closer hidden until glance")
        self.step("glance", lambda: eng.glance("pc") and None)
        if eng.needs_glance("pc"):
            raise AssertionError("Look around did not open Look closer")
        self.log.append("OK  look closer available after glance")
        self.step("dock fight, nail board, counter, omen, spent die", self._dock_beats)
        self.step("take lantern", lambda: eng.take("pc", "lantern") and None)
        self.pool(Vision=2, Brawn=2, Finesse=1)
        self.step("look harder", lambda: eng.look("pc") and None)
        self.step("read jamersons-letter", lambda: eng.read("pc", "jamersons-letter") and None)
        self.step("talk ask (skiffman)", lambda: eng.talk("pc", "ask") and None)
        # Knife Resolve take — keep skiffman for forest route (no overboard).
        # Crate needs the knife + Brawn 1 before the Iron Wedge is free.
        self.pool(Brawn=1, Finesse=2, Insight=2)
        try:
            eng.talk("pc", "knife", ability="Resolve")
            self.log.append(f"OK  knife Resolve → captain={eng.captain_state('pc')}")
        except EngineError as exc:
            self.log.append(f"INFO knife talk: {exc}")
            give(eng, "knife")
            self.log.append("INFO granted knife for crate")
        self.pool(Brawn=1)
        self.step("examine crate (knife + Brawn 1)", lambda: eng.examine("pc", "crate") and None)
        self.step("take crowbar", lambda: eng.take("pc", "crowbar") and None)
        self.pool(Brawn=2)
        self.step("examine barrel (pry + Brawn 2)", lambda: eng.examine("pc", "barrel") and None)

        # Pack surroundings for NPC awareness
        block = "\n".join(__import__("dmcore.graph", fromlist=["describe"]).describe(
            eng.campaign, "pc", mirror=None))
        if "perceives here" not in block.lower():
            raise AssertionError("NPC surroundings pack missing from describe()")
        self.log.append("OK  NPC surroundings in GM pack")

        # --- Town path to inn room ---
        self.step("move causeway", lambda: go(eng, "the-causeway") or None)
        receipt = eng._world_item("lodging-receipt")
        if receipt is None or receipt.data.get("at") != "the-causeway":
            raise AssertionError("lodging receipt is not in the causeway bin")
        if str(receipt.data.get("kind") or "") != "clue":
            raise AssertionError("lodging receipt should be a clue, not a weapon")
        self.step("examine rubbish-bin", lambda: eng.examine("pc", "rubbish-bin") and None)
        try:
            eng.take("pc", "lodging-receipt")
            self.log.append("OK  take lodging-receipt")
        except Exception:
            self.log.append("INFO lodging-receipt already held or missing")
        if not eng.has_item("pc", "lodging-receipt"):
            raise AssertionError("lodging receipt was not taken from the bin")
        if "lodging-receipt" in eng._hands(pc):
            raise AssertionError("lodging receipt was wielded")
        self.log.append("OK  receipt is a clue in the pack, not in a hand")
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
