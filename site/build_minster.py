"""Refresh the homepage excerpt: python3 site/build_minster.py [--check].

Export an allowlisted opening scene, not the full adventure and its secrets: the Slipway, and the
playable run from the first round to the Red Townsman, settled move by move by the real engine
(see minster_run.py). The page replays that data; it never decides an outcome.

Named pictures are checked by the Rust command in site/asset-check before anything is written.
Vendored copies are checked by the Rust command in site/vendor-check before anything is written.
A missing or stale copy fails the build. This script does not copy files or encode covers.
site/check_assets.py remains the missing-file and outside-site check. Pillow covers stay in
site/sync_vendor.py. dice.js, icon.svg, and audio are copied by copy-vendor-bytes, which this
script does not run.
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys

import yaml

SITE = Path(__file__).resolve().parent
ENGINE_DIR = SITE.parent / "engine"
SCENARIO = ENGINE_DIR / "scenarios" / "nightmare_dicebound.yaml"
sys.path.insert(0, str(ENGINE_DIR))

from dmcore.engine import Engine
from dmcore.scenario import Scenario, load_scenario
from dmcore.state import StateStore
from tests._util import FakeRoller

import minster_run


# The website tells only what the visitor can read or hear on the page. The
# journal wording below is the site's own, so each fact traces to Jamerson's
# letter, the skiffman's reply, or the wax the player examined.
SITE_JOURNAL = {
    "jamerson-letter": (
        "The Inspector's Letter",
        "Jamerson writes of a missing girl and a feeling that her vanishing is only the door "
        "into something larger. He says he is watched when he walks. He asks me to find him on "
        "the island before this place finishes what it has started.",
    ),
    "skiffman-first": (
        "The Man Who Will Not Stay",
        "The skiffman will not meet my eye. He says the fog is not natural. Weeks ago he brought "
        "another inspector here and has heard nothing since. His hand never leaves the fisher's knife "
        "at his belt, the one thing he trusts in this fog. He will not stay to see what the "
        "place is hiding, and he suggests I get back in the skiff.",
    ),
    "dock-barrel": (
        "The Red-Marked Barrel",
        "A strange sigil, pressed into the crimson wax sealing the barrel. I have seen that mark "
        "before, or dreamed I have. Somewhere in the margins of a case that never made the papers.",
    ),
}


def site_journal(entries):
    """The same entries, worded for the page."""
    out = []
    for entry in entries:
        if entry["id"] in SITE_JOURNAL:
            title, text = SITE_JOURNAL[entry["id"]]
            entry = {**entry, "title": title, "text": text}
        out.append(entry)
    return out


def play(sc, face):
    """Play one possible d20 result after the same four starting dice."""
    store = StateStore(":memory:")
    try:
        campaign = sc.build_campaign("homepage")
        store.create_campaign(campaign)
        engine = Engine(campaign, store=store, roller=FakeRoller([4, 2, 1, 4, face]))
        pool = engine.roll_round()
        engine.glance()
        study = engine.study_mark("pc", "barrel")
        gate = study["gate"]
        if gate["d20"] != face or pool != {"Vision": 1, "Insight": 1}:
            raise ValueError("Update the example round for Charles’s starting dice")
        result = {
            "total": gate["total"], "outcome": study["result"],
            "revealed": study["revealed"],
        }
        entry = None
        if study["revealed"]:
            recall = engine.recall_mark("pc", "barrel")
            entry = next(e for e in engine.journal_for("pc") if e["id"] in recall["unlocked"])
        return result, gate, entry
    finally:
        store.close()


# The entries the run can open, in the order Charles would meet them. The first three carry the
# page's own wording (see SITE_JOURNAL); the last two are the scenario's own words, unchanged.
JOURNAL_ORDER = ("jamerson-letter", "skiffman-first", "skiffman-gone", "dock-barrel", "townsman-first")


def journal_entries(sc):
    book = {entry["id"]: entry for entry in sc.journal}
    out = {}
    for key in JOURNAL_ORDER:
        entry = site_journal([book[key]])[0]
        out[key] = {"title": entry["title"], "text": " ".join(entry["text"].split())}
    return out


def pressed(barrel):
    """The sigil is impressed in the wax, not cut into the wood or the wax."""
    feature = {k: barrel[k] for k in ("id", "name", "text", "words", "mark")}
    prose = {**feature["mark"]["prose"], "seen": "Pressed into the wax is a crimson sigil, a brand rather than "
             "a maker's stamp. The lid stays sealed."}
    feature["mark"] = {**feature["mark"], "prose": prose}
    return feature


def starter(sc):
    """A self-contained, editable two-location excerpt, without campaign secrets or media dependencies."""
    dock = sc.locations[sc.starting_location]
    causeway = sc.locations["the-causeway"]
    barrel = next(f for f in dock.features if f["id"] == "barrel")
    npc = next(n for n in sc.raw["npcs"] if n["id"] == "the-captain")
    letter = next(i for i in sc.raw["items"] if i["id"] == "jamersons-letter")
    doc = {
        "id": "slipway-starter", "title": "The Slipway · Starter",
        "ruleset": sc.ruleset, "designer": sc.raw["designer"], "author": sc.raw["author"],
        "developer": sc.raw["developer"], "setup": sc.setup, "starting_location": dock.id,
        "objectives": [{"name": "Investigate the Slipway",
                        "description": "Question the skiffman and study the seal before taking the causeway."}],
        "locations": [
            {"id": dock.id, "name": dock.name, "description": dock.description,
             "exits": [causeway.id], "environment": dock.environment,
             "features": [pressed(barrel),
                          next(f for f in dock.features if f["id"] == "boat")]},
            {"id": causeway.id, "name": causeway.name, "exits": [dock.id],
             "environment": causeway.environment, "description": causeway.description},
        ],
        "npcs": [{k: npc[k] for k in ("id", "name", "location", "personality", "knowledge", "motivations")}
                 | {"lines": {"ask": npc["lines"]["ask"]}}],
        "party": [{k: v for k, v in sc.party[0].items() if k not in ("portrait", "background")}],
        "items": [{k: v for k, v in letter.items() if k != "sounds"}],
        "journal": site_journal([j for j in sc.journal if j["id"] in
                                 ("dock-arrival", "jamerson-letter", "skiffman-first", "dock-barrel")]),
    }
    scene = Scenario.from_dict(doc)
    issues = scene.validate()
    if issues:
        raise ValueError(issues)
    if not play(scene, 16)[2]:
        raise ValueError("The starter must support the same journal discovery")
    return yaml.safe_dump(doc, sort_keys=False, allow_unicode=True)


def excerpt(sc, check=True):
    dock = sc.locations[sc.starting_location]
    places = {}
    locks = {loc["id"]: loc.get("exit_locks", {}) for loc in sc.raw["locations"]}
    for key in (dock.id, "the-causeway", "the-town-square", "the-kiosk", "minster-abbey"):
        place = sc.locations[key]
        places[key] = {
            "name": place.name, "description": place.description,
            "features": [f["name"] for f in place.features if not f.get("hidden")],
            "exits": [sc.locations[e].name for e in place.exits],
            "hints": [lock["hint"] for lock in locks[key].values() if lock.get("hint")],
            "environment": place.environment,
        }
    tracks = {dock.ambience: dock.ambience_gain, dock.music: dock.music_gain}
    tracks.update({layer["file"]: layer["gain"] for layer in dock.ambience_layers})
    pc = sc.party[0]
    for folder, files in ((".audio", tracks), (".portraits", [pc["portrait"]])):
        for name in files:
            asset = SCENARIO.with_suffix(folder) / name
            if not asset.is_file():
                raise FileNotFoundError(asset)

    # The opening study, for the Studio panels: the engine's own difficulty for the barrel.
    result, example, entry = play(sc, 16)
    if not entry:
        raise ValueError("The example roll no longer unlocks the journal")

    skiffman = sc.npcs["the-captain"]
    if "knife" not in skiffman.data["lines"]["ask"].lower():
        raise ValueError("The skiffman's reply to the question no longer brings up the knife")
    return {
        "title": sc.title, "player": pc["name"], "portrait": pc["portrait"],
        "inventory": [sc.items[item].name for item in pc["inventory"]],
        "places": places, "tracks": tracks,
        "clock": [{"round": event["after_round"], "text": event["text"]}
                  for event in dock.clock if event["do"] in ("cast_off", "climate")],
        "speaker": skiffman.name, "dialogue": skiffman.data["lines"]["ask"],
        "letter": sc.items["jamersons-letter"].data["text"].strip(),
        "notes": {key: {"title": title, "text": text}
                  for key, (title, text) in SITE_JOURNAL.items() if key != "dock-barrel"},
        "difficulty": example["effective_dc"], "proficiency": example["proficiency"],
        "journal": journal_entries(sc),
        "run": minster_run.build(sc, check=check),
    }


def require_assets():
    """Fail the build when a named file is missing, empty, or leaves site/.

    The Rust checker is the gate. site/check_assets.py remains the equivalent
    command. Vendor staleness is not part of this call.
    """
    root = SITE.parent
    manifest = root / "site" / "asset-check" / "Cargo.toml"
    command = [
        "cargo",
        "run",
        "--quiet",
        "--locked",
        "--offline",
        "--manifest-path",
        str(manifest),
        "--",
        "--site",
        str(SITE),
    ]
    try:
        completed = subprocess.run(command, cwd=root)
    except OSError as err:
        sys.exit(f"site asset check needs cargo: {err}")
    if completed.returncode:
        sys.exit(completed.returncode)


def require_vendor():
    """Fail the build when a vendored copy is missing or its source has changed.

    The Rust checker is the gate. It does not copy files, encode WebP, or rewrite
    vendor-manifest.json. site/sync_vendor.py remains that copy. This is not a CI gate.
    """
    root = SITE.parent
    manifest = root / "site" / "vendor-check" / "Cargo.toml"
    command = [
        "cargo",
        "run",
        "--quiet",
        "--locked",
        "--offline",
        "--manifest-path",
        str(manifest),
        "--",
        "--site",
        str(SITE),
    ]
    try:
        completed = subprocess.run(command, cwd=root)
    except OSError as err:
        sys.exit(f"site vendor check needs cargo: {err}")
    if completed.returncode:
        sys.exit(completed.returncode)


def compact(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def dump(data):
    """Readable top level; the run's positions and outcomes are one line each."""
    run = data["run"]
    head = json.dumps({k: v for k, v in data.items() if k != "run"}, ensure_ascii=False, indent=2)
    rows = []
    for key, value in run.items():
        if key in ("n", "rec"):
            body = "[\n" + ",\n".join("    " + compact(item) for item in value) + "\n  ]"
        else:
            body = compact(value)
        rows.append(f"    {json.dumps(key)}: {body}")
    return head[:-2] + ',\n  "run": {\n' + ",\n".join(rows) + "\n  }\n}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--quick", action="store_true", help="skip the replay against a fresh engine")
    parser.add_argument(
        "--assets",
        action="store_true",
        help="only check named files and vendored copies, and do not write the excerpt",
    )
    args = parser.parse_args()
    require_assets()  # a missing picture should fail the build, not show as a broken image
    require_vendor()  # a stale or missing vendored file should fail the build, not ship
    if args.assets:
        sys.exit(0)
    scenario = load_scenario(str(SCENARIO))
    content = "// Generated by site/build_minster.py\nconst minster = " + dump(
        excerpt(scenario, check=not args.quick)) + ";\n"
    for filename, data in (("minster-data.js", content), ("slipway-starter.yaml", starter(scenario))):
        output = SITE / filename
        if args.check:
            if not output.exists() or output.read_text(encoding="utf-8") != data:
                sys.exit(f"Stale {filename}: run python3 site/build_minster.py")
        else:
            output.write_text(data, encoding="utf-8")
