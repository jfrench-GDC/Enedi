"""Tables that a model runs, played by Python and by Rust with the same replies.

Both hosts must ask the same questions in the same words, make the same play of
the answers, and save the same game.
"""
from __future__ import annotations

import json
import random
import re
from copy import deepcopy

import enedi_core
import pytest

from tests import test_catalogue_play_parity as parity
from dmcore import serve
from dmcore.graph import sync_perception
from dmcore.provider import Provider, ProviderResponse, RoutedProvider, gate_actions
from dmcore.serve import build_app


class Teller(Provider):
    """A model that says what it was told to say, and keeps what it was asked."""

    name = "ollama"
    model = "teller"

    def __init__(self):
        self.replies, self.asked = [], []

    def chat(self, messages, *, system=None, phase="decide", **kwargs):
        self.asked.append({"messages": deepcopy(messages), "system": system})
        reply = self.replies.pop(0)
        return ProviderResponse(narration=reply["narration"], actions=deepcopy(reply["actions"]),
                                raw="{}", error=reply.get("error"))


def _script(app) -> dict:
    scenario = app.scenario
    return {
        "title": scenario.title, "description": scenario.description, "voice": scenario.voice.strip(),
        "places": {place.id: {
            "name": place.name, "description": place.description, "modifies": place.modifies,
            "environment": place.environment, "exits": place.exits,
        } for place in scenario.locations.values()},
        "npcs": [{"id": npc.id, "name": npc.name, "data": {
            **npc.data, "personality": npc.personality, "motivations": npc.motivations,
            "knowledge": npc.knowledge, "relationships": npc.relationships,
        }} for npc in scenario.npcs.values()],
    }


def _modelled(app, routed: bool) -> Teller:
    """Put a model in the GM's chair."""
    from dmcore.gm import GM

    app._hold_live_rolls()
    app.engine.session_host = app.session.presence = None
    teller = Teller()
    provider = RoutedProvider(teller, teller) if routed else teller
    app.provider = app.session.provider = provider
    app.session.manual = False
    app.session.gm = GM(app.scenario, app.engine, provider)
    return teller


def _memory(app) -> dict:
    return {**parity._memory(app), "gm_history": app.session.gm.history[-8:]}


# A foe that came in during the turn has a new id each time the turn is played.
MADE_FOE = re.compile(r"_[0-9a-f]{12}\b")


def _asked(app, teller: Teller, request: dict, replies: list[dict], routed: bool) -> dict:
    app.engine.campaign.roller_state = app.engine.roller.capture()
    around = {**parity._around(app), "script": _script(app),
              "ai": {"name": app.provider.name, "model": "teller", "routed": routed}}
    table = {"profile": parity._profile(app.engine.campaign.ruleset), "around": around,
             "campaign": app.engine.campaign.to_dict(), "memory": _memory(app), "request": request}
    asked, given = [], []
    while True:
        native = json.loads(enedi_core.play_catalogue(json.dumps({**table, "replies": given})))
        if "ask" not in native:
            break
        assert native["campaign"] == json.loads(json.dumps(table["campaign"]))
        asked.append({key: native["ask"][key] for key in ("messages", "system")})
        given.append(replies[len(given)])
    assert not native.get("missing"), (request, native.get("reason"))
    teller.replies, teller.asked = deepcopy(replies), []
    status, body = serve.catalog_dispatch(app, deepcopy(request))
    app.engine.campaign.roller_state = app.engine.roller.capture()
    for pc in app._party_pcs():
        sync_perception(app.engine.campaign, pc.id)
    where = (request, given)
    ours, theirs = (parity._plain(json.loads(MADE_FOE.sub("_new", json.dumps(rows, ensure_ascii=False))))
                    for rows in (asked, teller.asked))
    assert not parity._differences(ours, theirs), (where, _first(ours, theirs))
    tidy = lambda value: parity._event_less(parity._plain(json.loads(json.dumps(value))))
    unlike = parity._differences(tidy(native["body"]), tidy(body))
    assert not unlike and native["status"] == status, (where, unlike)
    save = lambda campaign: _by_edge(parity._held(parity._off_the_table(parity._save(campaign))))
    unlike = parity._differences(save(native["campaign"]), save(app.engine.campaign.to_dict()))
    assert not unlike, (where, unlike)
    unlike = parity._differences(tidy(native["memory"]), tidy(_memory(app)))
    assert not unlike, (where, unlike)
    parity._hand_over(app, native)
    app.session.gm.engine = app.engine
    return {"asked": len(asked), "status": status, "campaign": native["campaign"]}


def _by_edge(save: dict) -> dict:
    return {**save, "edges": {edge: True for edge in save["edges"]}}


def _first(ours: list, theirs: list):
    """The first line of the first prompt that is not the same."""
    for mine, other in zip(ours, theirs):
        for one, two in zip([{"content": mine["system"]}, *mine["messages"]],
                            [{"content": other["system"]}, *other["messages"]]):
            left, right = one["content"].split("\n"), two["content"].split("\n")
            for at in range(max(len(left), len(right))):
                if left[at:at + 1] != right[at:at + 1]:
                    return {"rust": left[at:at + 12], "python": right[at:at + 12]}
    return f"{len(ours)} questions from Rust, {len(theirs)} from Python"


def _line(app, pick: random.Random) -> str:
    """Something a player types, about what is here or is not."""
    folk = list(app.engine.campaign.entities.values())
    here = app.engine.campaign.entities[app.engine.campaign.current_location]
    thing = pick.choice([ent.name for ent in folk if ent.kind in ("object", "npc")] or ["lamp"])
    place = pick.choice([ent.name for ent in folk if ent.kind == "location"])
    spot = pick.choice([str(row.get("name") or row.get("id")) for row in here.data.get("features") or []] or ["wall"])
    return pick.choice([
        "I look around.", "I look for anything hidden.", "I search the place.", f"I examine the {spot}.",
        f"I open the {spot} and look inside", f"I take the {thing}.", f"I read the {thing}.", f"I go to {place}.",
        f"I walk to {place} with care", f"I ask {thing} about the fog.", "Thank you, Captain.", "Captain, what is this place?",
        "What should I know about the bell?", "I ask him for the knife.", "I grab the knife from him!", "The knife is odd.",
        "Take me off this dock, cast off", "Go without me, I'll stay", "I blow out the lantern", "I light the candle again",
        "Hello there.", "I say nothing and wait.", "I pass", "I seal the frame", "I propose a warrant: the light is real",
    ])


def _reply(app, pick: random.Random) -> dict:
    """What a model answers: play and prose, some of it nobody asked for."""
    folk = list(app.engine.campaign.entities.values())
    names = {kind: [ent for ent in folk if ent.kind == kind] for kind in ("object", "npc", "location", "enemy", "pc")}
    thing = pick.choice(names["object"]) if names["object"] else names["pc"][0]
    person = pick.choice(names["npc"]) if names["npc"] else names["pc"][0]
    place, me = pick.choice(names["location"]), names["pc"][0]
    words = [
        "The fog closes over the boards.", f"You see the {thing.name}.", f'{person.name}: "Mind the water. The Duke of Orrery rules here."',
        f'{person.name} turns. "I keep to my work," he says. He offers nothing.', "You slip it into your coat.",
        "There is nothing else here; the light cannot see.", f"pc's hand shakes and pc waits by {place.name}.",
        str(place.data.get("description") or ""), str(thing.data.get("text") or thing.data.get("found") or ""),
        *[str(line) for line in person.data.get("knowledge") or []][:2],
        *[f'{person.name}: "{line}"' for line in person.data.get("knowledge") or []][:2],
    ]
    acts = [
        {"type": "look", "actor": "pc"}, {"type": "glance"}, {"type": "take", "actor": "pc", "item": thing.id},
        {"type": "read", "actor": "pc", "item": thing.id}, {"type": "move", "location": place.id},
        {"type": "move", "location": "<id from Ways out>"}, {"type": "depart"}, {"type": "remain"},
        {"type": "talk", "actor": "pc", "topic": pick.choice(["ask", "knife", "plea", person.id])},
        {"type": "transfer", "from": "pc", "to": person.id, "item": thing.id}, {"type": "sing"},
        {"type": "check", "actor": "pc", "ability": pick.choice(["Vision", "Listen", "Wits"]), "dc": 12},
        {"type": "damage", "target": me.id, "amount": 1}, {"type": "examine", "actor": "pc", "feature": "barrel"},
    ]
    if app.engine.campaign.ruleset == "dicebound":
        acts.append({"type": "roll_round", "actor": "pc"})
    return {"narration": pick.choice(["", "", " ".join(pick.sample(words, 2)), "\n".join(pick.sample(words, 3))]),
            "actions": gate_actions([pick.choice(acts) for _ in range(pick.choice([0, 0, 1, 1, 2, 3]))])}


def _play(app, routed: bool, pick: random.Random, rounds: int) -> dict:
    teller = _modelled(app, routed)
    seen = {"asked": 0, "turns": 0}
    seats = [pc.id for pc in app._party_pcs()]
    for person in list(app.engine.campaign.entities.values()):
        if app.engine.campaign.ruleset != "dicebound":
            # The made-up scene borrows a character whose dice its own game has no use for.
            person.data.pop("dice", None)
            person.data.pop("pool", None)
        sync_perception(app.engine.campaign, person.id)
    for _ in range(rounds):
        pressed = pick.random() < 0.4
        presses = parity._pool_presses(app.engine, pick) if app.engine.campaign.ruleset == "dicebound" \
            else parity._presses(app, seats[0], pick)
        path, body = pick.choice(presses) if pressed else ("/api/turn", {"text": _line(app, pick)})
        if path == "/api/gm/act":
            continue
        request = {"method": "POST", "path": path, "seat": seats[0], "gm": pick.random() < 0.2, "body": body}
        for _ in range(4):
            replies = [_reply(app, pick) for _ in range(12)]
            if pick.random() < 0.1:
                replies[1] = {"narration": "", "actions": [], "error": "no answer"}
            told = _asked(app, teller, request, replies, routed)
            seen["asked"] += told["asked"]
            seen["turns"] += told["status"] == 200 and path == "/api/turn"
            if not (told["campaign"].get("procedure_state") or {}).get("pending"):
                break
            request = {**request, "path": "/api/act", "body": {"type": "continue_roll"}}
    return seen


@pytest.mark.parametrize("routed", [False, True])
@pytest.mark.parametrize("place", ["the-dock", "the-causeway", "the-inn", "the-crypt"])
def test_a_model_runs_a_town_the_same(place, routed):
    pick = random.Random(f"{place}{routed}")
    app, _engine = parity._tale(pick.randrange(1000), pick, place)
    seen = _play(app, routed, pick, 16)
    assert seen["asked"] > 5 and seen["turns"] > 2


@pytest.mark.parametrize("name", parity.SCENES)
def test_a_model_runs_each_scene_the_same(name, tmp_path):
    pick = random.Random(name)
    path = parity._furnished(tmp_path) if name == "furnished" else parity.SCENARIOS / f"{name}.yaml"
    app = build_app(str(path), seed=5, manual=True, reset=True)
    seen = _play(app, pick.random() < 0.5, pick, 10)
    assert seen["asked"] > 3


@pytest.mark.parametrize("name, act", [
    ("nightmare_dicebound", {"type": "look"}),
    ("fixtures/relay_compact", {"type": "retrieve"}),
    ("fixtures/quorum_minimal", {"type": "retrieve"}),
])
def test_a_roll_that_names_nobody_is_the_same(name, act):
    app = build_app(str(parity.SCENARIOS / f"{name}.yaml"), seed=5, manual=True, reset=True)
    teller = _modelled(app, False)
    for person in list(app.engine.campaign.entities.values()):
        sync_perception(app.engine.campaign, person.id)
    seat, waited = app._party_pcs()[0].id, 0
    request = {"method": "POST", "path": "/api/turn", "seat": seat, "gm": False,
               "body": {"text": "I listen at the wall"}}
    replies = [{"narration": "", "actions": [act]}] + [{"narration": "You hear water.", "actions": []}] * 5
    for _ in range(5):
        told = _asked(app, teller, request, replies, False)
        assert told["status"] == 200
        if not (told["campaign"].get("procedure_state") or {}).get("pending"):
            break
        waited += 1
        request = {**request, "path": "/api/act", "body": {"type": "continue_roll"}}
        replies = replies[1:]
    assert 0 < waited < 5


@pytest.mark.parametrize("name", ["ember_hollow", "nightmare_dicebound"])
def test_an_action_that_leaves_something_out_is_refused_the_same(name):
    app = build_app(str(parity.SCENARIOS / f"{name}.yaml"), seed=5, manual=True, reset=True)
    teller = _modelled(app, False)
    for person in list(app.engine.campaign.entities.values()):
        sync_perception(app.engine.campaign, person.id)
    seat = app._party_pcs()[0].id
    # Each says one thing fewer than the last, down to its name alone.
    said = {
        "check": ["ability"], "system_check": ["ability"], "opposed": ["ability"], "defence": ["ability"],
        "attack": ["target"], "use_ability": ["actor", "item"], "equip": [], "unequip": [], "improvise": [],
        "strike": [], "damage": ["target"], "heal": ["target"], "transfer": ["from", "to"], "move": [],
        "force_exit": [], "objective": [], "fact": [], "condition": ["add"], "read": [], "take": [], "examine": [],
    }
    if name == "nightmare_dicebound":
        # Python fails with a server error here. Rust refuses it, as it does the others.
        del said["use_ability"]
    for kind, fields in said.items():
        for count in range(len(fields), -1, -1):
            act = {"type": kind, **{field: "pc" for field in fields[:count]}}
            told = _asked(app, teller, {"method": "POST", "path": "/api/turn", "seat": seat, "gm": False,
                                        "body": {"text": "I wait"}},
                          [{"narration": "", "actions": [act]}, *[{"narration": "Still.", "actions": []}] * 5], False)
            assert told["status"] == 200, act
            for _ in range(4):
                if not (told["campaign"].get("procedure_state") or {}).get("pending"):
                    break
                told = _asked(app, teller, {"method": "POST", "path": "/api/act", "seat": seat, "gm": False,
                                            "body": {"type": "continue_roll"}},
                              [{"narration": "Still.", "actions": []}] * 5, False)
