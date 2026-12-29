"""Start a one-seat procedure table for the requirement 22 browser test."""
from __future__ import annotations

import json
import os
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "engine"
sys.path.insert(0, str(ENGINE))

folder = tempfile.TemporaryDirectory()
content = Path(folder.name)
(content / "rulesets").mkdir()
(content / "scenarios").mkdir()
os.environ["DM_CONTENT"] = str(content)
os.environ["DM_DATA"] = str(content / "data")
os.environ["DM_STUDIO_WEB"] = ""  # These tests are for the older desk, also where Studio is built.

from dmcore import procedures, systems  # noqa: E402
from dmcore.provider import ScriptedProvider  # noqa: E402
from dmcore.serve import build_app, make_server  # noqa: E402

mark = procedures.construct("mark", "Mark", [
    {"op": "condition", "id": "frightened", "target": "self", "duration": {"turns": 2}},
])
mark["player_action"] = True
gain = procedures.construct("gain", "Gain", [
    {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
])
gain["player_action"] = True
book = procedures.document(
    [mark, gain],
    revision="browser-ids",
    resources=[{"id": "light", "label": "Light", "initial": 0, "max": 2, "owner": "personal"}],
    conditions=[{
        "id": "frightened", "label": "Frightened",
        "modifiers": [{"target": "mark", "delta": -2}],
    }],
)
systems.save_profile({
    "id": "authority", "name": "Authority", "family": "blank",
    "procedures": book, "procedures_intent": "replace",
})
scenario = content / "scenarios" / "browser-ids.yaml"
scenario.write_text(
    "\n".join([
        "id: browser-ids",
        "title: Room",
        "ruleset: authority",
        "starting_location: hall",
        "locations:",
        "- id: hall",
        "  name: Hall",
        "party:",
        "- id: ada",
        "  name: Ada",
        "  hp: 10",
        "facts: []",
        "",
    ]),
    encoding="utf-8",
)
token = "browser-ids-token"
app = build_app(
    str(scenario),
    db=str(content / "browser-ids.sqlite"),
    campaign_id="browser-ids",
    provider=ScriptedProvider(["The room stays still."]),
    seed=7,
    token=token,
    reset=True,
    manual=True,
)
httpd = make_server(app, "127.0.0.1", 0)
print(json.dumps({
    "base": f"http://127.0.0.1:{httpd.server_address[1]}",
    "token": token,
}), flush=True)
try:
    httpd.serve_forever()
finally:
    httpd.server_close()
    app.store.close()
    folder.cleanup()
