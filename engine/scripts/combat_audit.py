#!/usr/bin/env python3
"""Walk Dicebound combat end-to-end and print sequencing anomalies."""
from __future__ import annotations

import json
from typing import Any

from dmcore.dice import Roller
from dmcore.engine import Engine
from dmcore.scenario import load_scenario
from dmcore.session import execute_action
from dmcore.state import StateStore
from tests._util import FakeRoller


def show(label: str, eng: Engine, extra: dict | None = None) -> None:
    pc = eng.campaign.entity("pc")
    scene = eng._scene(pc, create=True)
    enemies = [
        e for e in eng.campaign.entities.values()
        if e.kind == "enemy" and e.alive()
        and e.data.get("location") == eng.campaign.current_location
    ]
    print(f"\n=== {label} ===")
    print(
        f"pc hp={pc.hp} sanity={pc.data.get('sanity')} pool={pc.data.get('pool')} "
        f"hands={pc.data.get('hands')} ready={pc.data.get('hand_ready')} "
        f"in_combat={eng.in_combat('pc')} threat={scene.get('threat')} "
        f"combat_round={scene.get('combat_round')}"
    )
    for e in enemies:
        print(
            f"  foe {e.id} {e.name} hp={e.hp}/{e.max_hp} ac={e.ac} "
            f"to_hit={e.data.get('to_hit')} dmg={e.data.get('damage')}"
        )
    pend = pc.data.get("pending_attack")
    if pend:
        print(
            "  PENDING "
            f"{pend.get('attacker_name')} d20={pend.get('d20')}+{pend.get('to_hit')} "
            f"={pend.get('total')} vs AC {pend.get('ac')}+def {pend.get('defence')} "
            f"= eff {pend.get('effective_ac')} would_hit={pend.get('would_hit')} "
            f"used={pend.get('used')} dmg={pend.get('damage')}"
        )
    else:
        print("  PENDING none")
    if extra:
        print("  result", json.dumps(extra, default=str)[:400])
    print("  engine._results tails:")
    for r in eng._results[-6:]:
        kind = r.get("kind")
        brief = {k: r.get(k) for k in list(r)[:8]}
        print(f"    {kind}: {brief}")


def wake_townsman(eng: Engine) -> None:
    pc = eng._resolve("pc")
    eng._scene(pc, create=True)["threat"] = True
    here = eng.campaign.current_location
    for e in eng.campaign.entities.values():
        if e.kind == "enemy" and e.data.get("encounter") == "red-procession":
            e.data["location"] = here


def take_knife(eng: Engine) -> None:
    world = eng._world_item("knife")
    here = eng.campaign.current_location
    if world is not None and world.data.get("at") != here:
        eng.add_item("pc", "knife")
        world.data["at"] = None
        world.data["held_by"] = "pc"
        return
    scene = eng._scene(eng._resolve("pc"), create=True)
    found = scene.setdefault("revealed", [])
    if "knife" not in found:
        found.append("knife")
    execute_action({"type": "take", "actor": "pc", "item": "knife"}, eng)


def main() -> None:
    scenario = load_scenario("scenarios/nightmare_dicebound.yaml")
    camp = scenario.build_campaign("combat-audit", seed=1)
    store = StateStore(":memory:")
    store.create_campaign(camp)
    eng = Engine(camp, store=store, roller=Roller(seed=1))
    show("start", eng)

    # Path A: out-of-combat pack slash (test_server reaction path)
    eng.roller = FakeRoller([1, 1, 10])  # pool Brawn3/Finesse1, enemy d20=10
    r = execute_action({"type": "roll_round", "actor": "pc"}, eng)
    show("after roll (pack path)", eng, r)
    take_knife(eng)
    show("after take knife", eng)
    eng._results.clear()
    r = execute_action(
        {"type": "use_ability", "actor": "pc", "item": "knife",
         "ability": "quick_slash", "target": "red townsman"},
        eng,
    )
    show("after quick_slash WITHOUT wake (should foe exist?)", eng, r)

    # Reset combat state for Path B: proper combat with equip readiness
    camp = scenario.build_campaign("combat-audit-b", seed=2)
    store = StateStore(":memory:")
    store.create_campaign(camp)
    eng = Engine(camp, store=store, roller=FakeRoller([1, 1]))
    show("B start", eng)
    eng.roller = FakeRoller([1, 1])
    execute_action({"type": "roll_round", "actor": "pc"}, eng)
    wake_townsman(eng)
    take_knife(eng)
    show("B woken + knife", eng)
    r = execute_action({"type": "equip", "actor": "pc", "item": "knife"}, eng)
    show("B equip knife (not ready yet)", eng, r)

    # Try attack before ready
    eng._results.clear()
    try:
        eng.roller = FakeRoller([16, 16])
        r = execute_action(
            {"type": "use_ability", "actor": "pc", "item": "knife",
             "ability": "hard_stab", "target": "red townsman"},
            eng,
        )
        show("B stab while not ready (unexpected ok)", eng, r)
    except Exception as e:
        print(f"\nB stab while not ready → {type(e).__name__}: {e}")

    # Next round activates knife
    eng.roller = FakeRoller([1, 1])
    execute_action({"type": "roll_round", "actor": "pc"}, eng)
    show("B after second roll (knife should be ready)", eng)

    # Fist while knife ready — leave pool for defence
    eng._results.clear()
    eng.roller = FakeRoller([18])  # fist d20
    # need enemy counter die too if hit
    eng.roller = FakeRoller([18, 11])  # hit, then enemy 11
    try:
        r = execute_action(
            {"type": "strike", "actor": "pc", "target": "red townsman",
             "attribute": "Brawn"},
            eng,
        )
        show("B fist strike", eng, r)
    except Exception as e:
        print(f"fist fail {type(e).__name__}: {e}")
        show("B fist fail state", eng)

    pend = eng.campaign.entity("pc").data.get("pending_attack")
    if pend:
        # Try all three reactions for affordability
        pool = dict(eng.campaign.entity("pc").data.get("pool") or {})
        print(f"\n  defence options with pool {pool}:")
        for rid in ("block", "dodge", "cover"):
            cost = next(
                (x.get("cost") for x in (pend.get("reactions") or []) if x.get("id") == rid),
                {},
            )
            ok = all(int(pool.get(k, 0) or 0) >= int(v) for k, v in (cost or {}).items())
            print(f"    {rid} cost={cost} affordable={ok}")

        # Block
        before_hp = eng.campaign.entity("pc").hp
        r = execute_action({"type": "react", "actor": "pc", "reaction": "block"}, eng)
        show("B after block", eng, r)
        r = execute_action({"type": "resolve", "actor": "pc"}, eng)
        show("B after resolve", eng, r)
        print(f"  hp change {before_hp} → {eng.campaign.entity('pc').hp}")

    # Path C: knife hard_stab then counter with empty defence pool
    camp = scenario.build_campaign("combat-audit-c", seed=3)
    store = StateStore(":memory:")
    store.create_campaign(camp)
    eng = Engine(camp, store=store, roller=FakeRoller([1, 1]))
    execute_action({"type": "roll_round", "actor": "pc"}, eng)
    wake_townsman(eng)
    take_knife(eng)
    execute_action({"type": "equip", "actor": "pc", "item": "knife"}, eng)
    eng.roller = FakeRoller([1, 1])
    execute_action({"type": "roll_round", "actor": "pc"}, eng)
    show("C ready for hard_stab", eng)
    eng._results.clear()
    # Spend Brawn on stab; enemy high roll
    eng.roller = FakeRoller([16, 16, 19, 4])  # gate (maybe omen), enemy 19, damage
    r = execute_action(
        {"type": "use_ability", "actor": "pc", "item": "knife",
         "ability": "hard_stab", "target": "red townsman"},
        eng,
    )
    show("C after hard_stab", eng, r)
    pend = eng.campaign.entity("pc").data.get("pending_attack")
    if pend:
        pool = eng.campaign.entity("pc").data.get("pool") or {}
        print(f"  Can player defend? pool={pool}")
        for rid in ("block", "dodge", "cover"):
            try:
                execute_action({"type": "react", "actor": "pc", "reaction": rid}, eng)
                show(f"C react {rid} ok", eng)
            except Exception as e:
                print(f"  react {rid} → {type(e).__name__}: {e}")
        before = eng.campaign.entity("pc").hp
        r = execute_action({"type": "resolve", "actor": "pc"}, eng)
        show("C take the blow", eng, r)
        print(f"  hp {before} → {eng.campaign.entity('pc').hp}")

    # Path D: miss should NOT open pending
    camp = scenario.build_campaign("combat-audit-d", seed=4)
    store = StateStore(":memory:")
    store.create_campaign(camp)
    eng = Engine(camp, store=store, roller=FakeRoller([1, 1]))
    execute_action({"type": "roll_round", "actor": "pc"}, eng)
    wake_townsman(eng)
    take_knife(eng)
    execute_action({"type": "equip", "actor": "pc", "item": "knife"}, eng)
    eng.roller = FakeRoller([1, 1])
    execute_action({"type": "roll_round", "actor": "pc"}, eng)
    eng._results.clear()
    eng.roller = FakeRoller([2, 2])  # fail gate
    r = execute_action(
        {"type": "use_ability", "actor": "pc", "item": "knife",
         "ability": "quick_slash", "target": "red townsman"},
        eng,
    )
    show("D miss / fail slash", eng, r)
    assert eng.campaign.entity("pc").data.get("pending_attack") is None, \
        "FAIL: miss opened pending attack"

    # Path E: Engine.attack always pending? (legacy path)
    camp = scenario.build_campaign("combat-audit-e", seed=5)
    store = StateStore(":memory:")
    store.create_campaign(camp)
    eng = Engine(camp, store=store, roller=FakeRoller([1]))
    wake_townsman(eng)
    foe = next(
        e for e in eng.campaign.entities.values()
        if e.kind == "enemy" and e.data.get("location") == eng.campaign.current_location
    )
    # Give PC to_hit/damage like a sheet attacker
    pc = eng.campaign.entity("pc")
    pc.data["to_hit"] = 0
    pc.data["damage"] = "1d4"
    eng.roller = FakeRoller([3, 10])  # miss natural 3, but still may open pending
    try:
        out = eng.attack("pc", foe.id)
        show("E Engine.attack on miss", eng, out.to_dict())
        if pc.data.get("pending_attack"):
            print("  BUG: Engine.attack opened pending on a miss")
    except Exception as e:
        print(f"E attack error {type(e).__name__}: {e}")


if __name__ == "__main__":
    main()
