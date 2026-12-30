"""A game whose rulebook was changed or copied plays on the Rust host, without Python, by its author's rules."""

from __future__ import annotations

import json
import os

import pytest
import yaml

from dmcore import serve, systems
from dmcore.creation import premades
from dmcore.playtest_stats import feature_manifest
from dmcore.provider import ScriptedProvider
from dmcore.scenario import load_scenario
from dmcore.serve import build_app
from dmcore.state import StateStore
from dmcore.synthetic_play import run_automated_playtests

from . import test_catalogue_live_table as live
from . import test_catalogue_stats as stats
from .test_catalogue_play_parity import _differences

FAMILY_BOOKS = {name: {"family": name, "sheet": sheet} for name, sheet in systems._AUTHORED_FAMILIES.items()}
HOUSE = {
    # A rulebook of any family may say this, and still plays by its own family.
    "pool": True,
    "name": "House Rules", "voice": "Short words.", "art": "own.yaml|cover.jpg", "notes": "Ours.",
    "labels": {"look": "Peer"}, "wait": {"narration": "Hold on."}, "credit": {"designer": " Ada "},
    "journal": ["help", "gear", "nonsense"], "rail": {"play": "Go", "hands": None},
    "layout": {"player": {"play": ["sheet", "journal", "nonsense"], "off": ["seen"]}, "gm": {"scene": ["readouts"]}},
    "kit": {"items": {"rope": {"id": "rope", "name": "Rope", "notes": "Fifty feet."}}},
    "world": {"climates": {"murk": {"label": "Murk", "severity": 2, "vision": -1, "sanity": 0, "entry_heal": 0}}},
}
CHANGED = {
    "d20": {"attributes": ["STR", "DEX", "CON", "INT", "WIS", "CHA", "LCK"], "rules": {"crit_mult": 3}},
    "storyteller": {"rules": {"difficulty": 7, "attributes": ["Strength", "Charisma", "Wits", "Nerve"], "abilities": ["Brawl", "Hexes"]}},
    "pool": {"rules": {"attributes": ["Strength", "Wits"], "skills": ["Fight", "Endure", "Shoot"], "success_on": 5}},
    "ore": {"attributes": ["Body", "Mind"]},
    "brp": {"forked_from": "brp"},
    "dicebound": {"rules": {
        "attributes": ["Grit", "Finesse", "Insight"], "die_sides": 6, "face_cap": 2, "fist_attributes": ["Finesse"],
        "fist_damage": 3, "crit_natural": 19, "crit_multiplier": 3, "recall_cost": {"Grit": 2}, "bargain_die": "coal", "bargain_seed": 9}},
    "fate": {"forked_from": "contextbound", "hands": True},
}


def _program(family: str) -> dict:
    """A copy saved in Studio keeps the check of the game it was made from."""
    if family == "pool":
        return {"check_program": "thresholds", "characters": [
            {"id": row["id"], **row["draft"]} for row in premades("year-zero")]}
    source = next(row for row in systems.PROFILES.values() if row["family"] == family)
    cast = [{"id": row["id"], **row["draft"]} for row in premades(source["id"], source)]
    return {"characters": cast,
            **{key: source[key] for key in ("check_program", "action_programs") if key in source}}


@pytest.mark.parametrize("changed", [False, True], ids=["copied", "changed"])
@pytest.mark.parametrize("family", sorted(FAMILY_BOOKS))
def test_a_copied_rulebook_plays_without_python(family, changed, tmp_path, monkeypatch):
    book = {**FAMILY_BOOKS[family], **_program(family), "name": f"My {family}"}
    if changed:
        book |= {**HOUSE, **CHANGED.get(family, {})}
    _plays(f"my-{family}", book, tmp_path, monkeypatch)


@pytest.mark.parametrize("game", ["d20", "coc7", "ember-lite", "contextbound", "storyteller", "dicebound"])
def test_a_changed_shipped_rulebook_plays_without_python(game, tmp_path, monkeypatch):
    _plays(game, {**HOUSE, **CHANGED.get(game, {})}, tmp_path, monkeypatch)


# Shipped as rulebook files, so an author changes the file itself. Each has its own cast and shelf.
@pytest.mark.parametrize("change", ["word", "copy"])
@pytest.mark.parametrize("game", ["contextbound", "relay-compact", "vampire-masquerade",
                                  "world-of-darkness", "year-zero"])
def test_a_shipped_rulebook_file_with_one_word_changed_plays_without_python(game, change, tmp_path, monkeypatch):
    book = json.loads((systems.OVERLAY_DIR / f"{game}.json").read_text(encoding="utf-8"))
    ruleset = game
    if change == "copy":
        ruleset = f"our-{game}"
        cast = [{"id": row["id"], **row["draft"]} for row in premades(game)]
        book |= {"name": "Ours", "forked_from": game, "characters": cast}
        source = systems.PROFILES.get(game, {})
        book |= {key: source[key] for key in ("check_program", "action_programs") if key in source}
        book.pop("id")
    _plays(ruleset, book | {"voice": "Short words."}, tmp_path, monkeypatch)


RELAY = json.loads((systems.OVERLAY_DIR / "relay-compact.json").read_text(encoding="utf-8"))
OPS = {"propose": "insert_warrant", "cite": "add_cites", "challenge": "open_challenge", "revise": "amend_warrant",
       "retrieve": "reveal_fact", "seal": "seal_frame", "pass": "wait"}


def _relay(rename: bool) -> dict:
    book = json.loads(json.dumps(RELAY)) | {"name": "Our Relay", "forked_from": "relay-compact"}
    book.pop("id")
    book["characters"] = [{"id": row["id"], **row["draft"]} for row in premades("quorum")]
    if rename:
        protocol = book["kernels"]["protocol"]
        for move in protocol["moves"]:
            move |= {"id": f"our_{move['id']}", "op": OPS[move["id"]], "cost": {"Attention": 1}}
            move.pop("discounts", None)
        protocol["win"] = {"min_seals": "all", "max_open_challenges": None}
        protocol["lose"] = {"ticks_lte": 0, "drift_gte": 5}
        book |= HOUSE
    return book


@pytest.mark.parametrize("renamed", [False, True], ids=["copied", "renamed"])
def test_a_copied_debate_plays_without_python(renamed, tmp_path, monkeypatch):
    named = "our_{}" if renamed else "{}"
    throw = ("gm", "/api/act", {"type": "continue_roll"})
    moves = []
    for key, (move, words) in enumerate([
            ("propose", {"text": "The bearing holds", "cites": ["seed-carrier"]}), ("retrieve", {}), ("pass", {}),
            ("propose", {"text": "Nobody knows", "gap": True}), ("challenge", {}), ("seal", {}), ("pass", {})]):
        body = {"type": named.format(move), "command_id": f"move-{key}", **words}
        moves += [("gm", "/api/act", body), throw]
    moves += [("player", "/api/turn", {"text": "Propose a warrant: It holds"}), throw]
    scene = yaml.safe_load((live.SCENARIOS / "signal_accord.yaml").read_text(encoding="utf-8"))
    # Alone at the table, each move ends a round.
    scene |= {"ruleset": "our-relay", "party": scene["party"][:1],
              "facts": [{**fact, "known_by": []} for fact in scene["facts"]]}
    done = _plays("our-relay", _relay(renamed), tmp_path, monkeypatch,
           yaml.safe_dump(scene, sort_keys=False), moves)
    assert done >= {named.format(move) for move in ("propose", "pass", *([] if renamed else ["seal"]))}


@pytest.mark.parametrize("name", ["our-relay", "dicebound"])
def test_the_gm_desk_of_a_copied_game_has_the_same_calendar_and_shelf(name, tmp_path, monkeypatch):
    # The author's knife has the id of a shipped one, and it is the author's that counts.
    knife = {"id": "knife", "name": "Our Knife", "notes": "Blunt."}
    book = _relay(False) if name == "our-relay" else {**HOUSE, "kit": {"items": {**HOUSE["kit"]["items"], "knife": knife}}}
    _book(name, book, tmp_path, monkeypatch)
    path = tmp_path / "yard.yaml"
    path.write_text(live.FIGHT.format(ruleset=name), encoding="utf-8")
    app = build_app(str(path), db=str(tmp_path / "python.sqlite"), campaign_id="table", seed=5, manual=True,
                    provider=ScriptedProvider(), validate=True)
    asked = {"method": "GET", "path": "/api/gm/world", "seat": "", "gm": True, "body": None}
    expected = serve.catalog_dispatch(app, asked)[1]
    app.store.close()
    gm = live.Seat("host-of-this-test")
    monkeypatch.setitem(os.environ, "ENEDI_TABLE_CONTENT", str(tmp_path))
    with live._host(path, tmp_path / "table.sqlite", gm):
        _, told = gm.ask("/api/gm/world")
    assert told["genre"] == expected["genre"]
    assert told["kit_items"] == expected["kit_items"]
    assert name != "dicebound" or knife["name"] in [row["name"] for row in told["kit_items"]]
    assert told["desk"]["calendar"]["months"] == expected["desk"]["calendar"]["months"]


def test_a_die_with_too_many_sides_is_refused(tmp_path, monkeypatch):
    _book("dicebound", {"rules": {"die_sides": 10**12}}, tmp_path, monkeypatch)
    path = tmp_path / "yard.yaml"
    path.write_text(live.FIGHT.format(ruleset="dicebound"), encoding="utf-8")
    monkeypatch.setitem(os.environ, "ENEDI_TABLE_CONTENT", str(tmp_path))
    with pytest.raises(AssertionError, match="dicebound. cannot be played. It has over 1,000"):
        with live._host(path, tmp_path / "table.sqlite"):
            pass


@pytest.mark.parametrize("ruleset, book, why", [
    ("my-game", None, "not on this computer"),
    ("my-game", '{"family": ', "could not be read"),
    ("my-game", '{"name": "Mine"}', "no engine for its family"),
    ("my-game", '{"family": "nobody-has-this"}', "no engine for its family"),
    ("my-game", '{"family": "blank", "sheet": "written"}', "no engine for its family"),
    ("my-game", '{"family": "dicebound", "sheet": "dice", "forked_from": "dicebound"}', "no engine for its family"),
    ("my-game", '{"family": "dicebound", "sheet": "dice", "forked_from": "dicebound", "creation": {"sections": []}}',
     "It has no actions left"),
], ids=["deleted", "cut-off", "no-family", "unknown-family", "written", "plain-copy", "emptied-copy"])
def test_a_rulebook_that_cannot_be_played_is_refused(ruleset, book, why, tmp_path, monkeypatch):
    books = tmp_path / "rulesets"
    books.mkdir()
    if book is not None:
        (books / f"{ruleset}.json").write_text(book, encoding="utf-8")
    monkeypatch.setattr(systems, "OVERLAY_DIR", books)
    path = tmp_path / "yard.yaml"
    path.write_text(live.FIGHT.format(ruleset=ruleset), encoding="utf-8")
    with pytest.raises((ValueError, KeyError)):
        build_app(str(path), db=str(tmp_path / "python.sqlite"), campaign_id="table", manual=True,
                  provider=ScriptedProvider(), validate=True)
    monkeypatch.setitem(os.environ, "ENEDI_TABLE_CONTENT", str(tmp_path))
    with pytest.raises(AssertionError, match=f"“{ruleset}” cannot be played.*{why}"):
        with live._host(path, tmp_path / "table.sqlite"):
            pass


DICE_BOOKS = {
    "a_world": {"world": HOUSE["world"]},
    "numbers": CHANGED["dicebound"],
    "words": {"name": "Ours"},
    "light": {"rules": {"env_severity": {"dim": 0, "deep fog": 1, "fog": 1, "night": 4}, "env_sanity": {"night": -2, "lit": 1}}},
    "no_step_at_0": {"rules": {"env_severity": {"dim": 1, "fog": 6}, "env_sanity": {"dim": 0, "lit": -2}}},
    "free": {"rules": {"bargain_npc": "", "bargain": {}, "recall_cost": {}, "fist_attributes": ["Nothing"], "fumble_natural": 2}},
    "party": {"starter_party": [{"name": "Ash", "dice": [{"id": "oak", "faces": [{"Brawn": 1}, "blank", 3]}]}]},
}


@pytest.mark.parametrize("name", sorted(DICE_BOOKS))
def test_a_changed_dice_game_writes_the_same_procedures(name, tmp_path, monkeypatch):
    """The game's own document is what Rust plays the pool by, so it is compared whole."""
    _plays("dicebound", DICE_BOOKS[name], tmp_path, monkeypatch)
    pins = []
    for file in ("table.sqlite.catalog.sqlite", "python.sqlite"):
        pins.append(live._campaign(tmp_path / file).runtime["dicebound"])
    assert not _differences(*pins)


@pytest.mark.parametrize("name", ["d20", "pool", "storyteller", "dicebound", "debate"])
def test_stats_plays_a_changed_rulebook_without_python(name, tmp_path, monkeypatch):
    ruleset, book = f"my-{name}", {**FAMILY_BOOKS.get(name, {}), **HOUSE, **CHANGED.get(name, {})}
    if name == "debate":
        book = _relay(True)
    elif name == "dicebound":
        ruleset = name
    else:
        book |= _program(name)
    _book(ruleset, book, tmp_path, monkeypatch)
    monkeypatch.setenv("ENEDI_TABLE_CONTENT", str(tmp_path))
    path = tmp_path / "yard.yaml"
    path.write_text(live.FIGHT.format(ruleset=ruleset), encoding="utf-8")
    ours, theirs = tmp_path / "rust.sqlite", tmp_path / "python.sqlite"
    scenario = load_scenario(str(path))
    store = StateStore(str(theirs))
    expected = run_automated_playtests(
        scenario, store, n_det=2, n_live=0, step_cap=30, use_llm=False,
        manifest=feature_manifest(scenario.raw, scenario.ruleset))
    store.close()
    monkeypatch.setenv("DM_PYTHON", "/no/python/here")
    played = stats._ask(ours, "--cmd", "batch", "--scenario", str(path), "--n-det", "2", "--n-live", "0", "--step-cap", "30")
    assert len(played["runs"]) == 2 and played["runs"][0]["steps"] > 1
    for mine, other in zip(played["runs"], expected["runs"]):
        kept = [stats._kept(ours, mine), stats._kept(theirs, other)]
        for save in kept:
            if save["campaign"]["runtime"]["kind"] == "declarative":
                assert save["campaign"]["runtime"].pop("revision") and save["campaign"]["runtime"].pop("digest")
        assert not _differences({**mine, "campaign_id": ""}, {**other, "campaign_id": ""})
        assert not _differences(*kept)
        again = stats._ask(ours, "--cmd", "replay", "--scenario-id", scenario.id, "--campaign", mine["campaign_id"])
        assert again["ok"], again


def test_a_file_with_rules_and_no_places_is_refused(tmp_path):
    path = tmp_path / "rules.yaml"
    path.write_text("ruleset: d20\nsecret: hush\n", encoding="utf-8")
    with pytest.raises(ValueError, match="not imported"):
        build_app(str(path), db=str(tmp_path / "python.sqlite"), campaign_id="table")
    with pytest.raises(AssertionError, match="This file has rules and no places"):
        with live._host(path, tmp_path / "table.sqlite"):
            pass


def _book(ruleset: str, book: dict, tmp_path, monkeypatch) -> None:
    books = tmp_path / "rulesets"
    books.mkdir()
    (books / f"{ruleset}.json").write_text(json.dumps(book), encoding="utf-8")
    monkeypatch.setattr(systems, "OVERLAY_DIR", books)


def _plays(ruleset: str, book: dict, tmp_path, monkeypatch, scene: str = live.FIGHT, more: list = ()) -> set:
    _book(ruleset, book, tmp_path, monkeypatch)
    path = tmp_path / "yard.yaml"
    path.write_text(scene.format(ruleset=ruleset) if scene is live.FIGHT else scene, encoding="utf-8")
    app = build_app(str(path), db=str(tmp_path / "python.sqlite"), campaign_id="table", seed=5, manual=True,
                    provider=ScriptedProvider(), validate=True)
    app._hold_live_rolls()
    seat = app._party_pcs()[0].id
    done = set()
    gm, player = live.Seat("host-of-this-test"), live.Seat("guest-of-this-test")
    monkeypatch.setitem(os.environ, "ENEDI_TABLE_CONTENT", str(tmp_path))
    with live._host(path, tmp_path / "table.sqlite", gm, player):
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        asked = {"method": "GET", "path": "/api/state", "seat": seat, "gm": False}
        ours, theirs = player.ask("/api/state")[1], serve.catalog_dispatch(app, asked)[1]
        # No desk reads a family's rules written out as procedures, only the names on the sheet.
        unlike = [line for line in _differences(ours["system"], json.loads(json.dumps(theirs["system"])))
                  if not line.startswith(".procedures.") or line.startswith(".procedures.sheet.")]
        assert not unlike
        theirs = json.loads(json.dumps(theirs))
        for key in ("schema", "premades", "template", "ruleset_name"):
            assert not _differences((ours["character_choice"] or {}).get(key), (theirs["character_choice"] or {}).get(key)), key
        for who, route, body in [*live._presses(app.scenario), *more]:
            if route == "/api/character/check" or not body.get("id", True):
                continue
            status, reply = {"gm": gm, "player": player}[who].ask(route, body)
            wanted = {"method": "POST", "path": route, "body": body, "gm": who == "gm",
                      "seat": "" if who == "gm" else seat}
            expected, answer = serve.catalog_dispatch(app, wanted)
            assert (status, reply.get("error")) == (expected, answer.get("error")), (who, route, body)
            if status == 200:
                done.add(body.get("type"))
    app.store.close()
    ours, theirs = tmp_path / "table.sqlite.catalog.sqlite", tmp_path / "python.sqlite"
    saves = [live._saved(ours), live._saved(theirs)]
    for save in saves:
        runtime = save["campaign"]["runtime"]
        if runtime["kind"] == "declarative":
            # Each side marks the book it read in its own way, and seals the pin with that mark.
            assert runtime.pop("revision") and runtime.pop("digest")
    assert not _differences(*saves)
    assert not _differences(live._log(ours), live._log(theirs))
    return done
