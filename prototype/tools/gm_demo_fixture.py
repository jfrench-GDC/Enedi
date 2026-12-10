"""Write the Studio GM-screen demo fixture from a real engine run.

    cd prototype && PYTHONPATH=. python tools/gm_demo_fixture.py

Plays a short GM session on The Bell's Red Requiem (spawned foes,
initiative, notes, a table, a battle board, a handout) and writes the GM world
plus the player-facing state to ``studio/assets/demo/gm-demo.json`` so the
Studio demo scenes and tests render engine-shaped data.
"""

from __future__ import annotations

import json
import os
import tempfile
from pathlib import Path

from dmcore import gm_desk
from dmcore.provider import ScriptedProvider
from dmcore.serve import App, _request_ctx, build_app

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "studio" / "assets" / "demo" / "gm-demo.json"


def main() -> None:
    os.chdir(ROOT / "prototype")
    tmp = tempfile.mkdtemp()
    app = build_app(
        "scenarios/nightmare_dicebound.yaml",
        db=os.path.join(tmp, "c.db"),
        campaign_id="gm-demo",
        provider=ScriptedProvider(["ok"]),
        token="t",
        reset=True,
        manual=True,
    )

    def run(**body):
        app.gm_desk()
        return app.commit_action(App.gm_act, body)

    app.commit_action(App.keep_dice, 15, 10)
    world = gm_desk.world(app)
    here = world["here"]
    pc = world["party"][0]["id"]
    for place in world["locations"][:4]:
        run(op="reveal_place", location=place["id"])
    spawned = run(op="spawn", template=world["bestiary"][0]["id"], count=2)["spawned"]
    run(op="start_fight")
    run(op="init_roll")
    run(op="damage", target=spawned[0], amount=1)
    run(op="condition", target=spawned[1], add="frightened")
    run(op="time", minutes=75)
    run(op="weather_set", label="Sea fret rolling in off the mudflats")
    run(op="environment", location=here, environment="fog")
    run(op="roll", formula="2d6+1", label="Bell tower", public=True)
    run(op="note_save", title="Session one", body="The party lands at [[The Slipway]]. Watch the [[Red Townsman]].\nRemember the bell.")
    run(op="sticky_save", text="Bell rings at midnight")
    run(op="table_save", name="Fishing village rumours", rows=["The harbourmaster drinks with strangers.", "Lights in the bell tower.", "Nets came up red."])
    run(op="generate_npc")
    run(op="battle_grid", cols=14, rows=9)
    run(op="battle_fog", enabled=True, reveal_all=False, cells=[[x, y] for x in range(0, 8) for y in range(0, 6)])
    run(op="battle_marker", label="Bell rope", x=5, y=3)
    board = gm_desk.battle_board(app, here)
    foes = [token for token in board["tokens"] if token["kind"] == "enemy"]
    for n, token in enumerate(foes):
        run(op="battle_token", token=token["id"], x=6 + n, y=2 + n)
    if foes:
        run(op="battle_hide", token=foes[0]["id"], hidden=False)
    run(op="show", kind="handout", title="A note nailed to the dock", text="Turn back. The bell does not ring for the living.")
    run(op="give", to=pc, item=world["kit_items"][0]["id"])

    world = gm_desk.world(app)
    app.claim_seat(pc, label="Justin")
    _request_ctx.gm = True
    _request_ctx.seat = pc
    state = app.state_payload()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps({"world": world, "state": state}, indent=1, sort_keys=True) + "\n")
    print(f"wrote {OUT.relative_to(ROOT)} ({OUT.stat().st_size // 1024} KB)")


if __name__ == "__main__":
    main()
