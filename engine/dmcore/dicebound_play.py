"""Dicebound catalogue pin and the seated Rust route for new campaigns.

A new Dicebound table keeps its check pin and also stores the procedure
document that opens the pool, edits a face, studies, recalls, readies a
hand, plays a card, snatches an improvised object, keeps Quilp's bargain,
strikes, reacts, counts the dock clock, charges a hurt face, and stages
or lands an enemy blow. A save whose runtime has no ``dicebound`` pin
stays on the catalog engine. Python does not decide those verbs once
that pin is present. Names and costs come from the authored book.
"""
from __future__ import annotations

import json
import re
from copy import deepcopy

from .dice import canonical_attribute, normalise_face
from .procedures import construct, document


REVISION = "dicebound-routes-6"
OWNED = (
    "roll_round", "spend_face", "strike", "study", "recall", "equip",
    "react", "resolve", "use_ability", "improvise", "quilp_bargain",
)
# The verbs that wait for Continue before their first die, on a pin or not.
WAITS = ("roll_round", "strike", "study", "react", "use_ability", "improvise")
_DAMAGE = re.compile(r"^\s*(\d*)d(\d+)([+-]\d+)?\s*$", re.IGNORECASE)


def catalog_document(profile: dict | None = None) -> dict:
    """The authored Dicebound decisions for one book."""
    from .systems import profile_for

    profile = profile or profile_for("dicebound")
    rules = profile.get("rules") or {}
    attributes = [str(name) for name in (rules.get("attributes") or profile.get("attributes") or []) if str(name).strip()]
    cap = max(1, int(rules.get("face_cap") or 1))
    sides = max(2, int(rules.get("die_sides") or 4))
    starter = ((profile.get("starter_party") or [{}])[0]).get("dice") or []
    dice = []
    for row in starter:
        if not isinstance(row, dict) or not row.get("id"):
            continue
        faces = [normalise_face(face) for face in (row.get("faces") or [])]
        while len(faces) < sides:
            faces.append({})
        dice.append({"id": str(row["id"]), "cap": cap, "faces": faces[:sides]})
    if not dice:
        dice = [{"id": "iron", "cap": cap, "faces": [{} for _ in range(sides)]}]
    bargain_die = str(rules.get("bargain_die") or "").strip()
    if bargain_die and not any(str(row.get("id")) == bargain_die for row in dice):
        dice.append({"id": bargain_die, "cap": cap, "faces": [{} for _ in range(sides)]})
    resources = [
        {"id": "face_points", "label": "Face points", "min": 0, "max": 99,
         "initial": 0, "owner": "personal"},
        {"id": "proficiency", "label": "Proficiency", "min": 0, "max": 99,
         "initial": 0, "owner": "personal"},
        {"id": "sigil", "label": "Sigil", "min": 0, "max": 1, "initial": 0, "owner": "personal"},
        {"id": "recalled", "label": "Recalled", "min": 0, "max": 1, "initial": 0, "owner": "personal"},
        {"id": "hp", "label": "Hit points", "min": 0, "max": 999, "initial": 1, "owner": "personal"},
        {"id": "shown_hurt", "label": "Hurt faces shown", "min": 0, "max": 9,
         "initial": 0, "owner": "personal"},
        {"id": "delay", "label": "Delay", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
        {"id": "sanity", "label": "Sanity", "min": 0, "max": 999, "initial": 1, "owner": "personal"},
        {"id": "due_beat", "label": "Due beat", "min": 0, "max": 32, "initial": 0, "owner": "personal"},
        {"id": "dice_unlocked", "label": "Dice unlocked", "min": 0, "max": 9,
         "initial": 0, "owner": "personal"},
        {"id": "omen", "label": "Omen", "min": 0, "max": 20, "initial": 0, "owner": "personal"},
        {"id": "captain_left", "label": "Captain left", "min": 0, "max": 1,
         "initial": 0, "owner": "personal"},
        {"id": "threat_up", "label": "Threat", "min": 0, "max": 1, "initial": 0, "owner": "personal"},
        {"id": "climate_shift", "label": "Climate", "min": 0, "max": 1,
         "initial": 0, "owner": "personal"},
        {"id": "attack_row", "label": "Attack row", "min": 0, "max": 32,
         "initial": 0, "owner": "personal"},
        {"id": "light_level", "label": "Light", "min": -20, "max": 20,
         "initial": 0, "owner": "personal"},
        {"id": "scaled_damage", "label": "Scaled damage", "min": 0, "max": 999,
         "initial": 0, "owner": "personal"},
        {"id": "status_on", "label": "Status beat", "min": 0, "max": 1,
         "initial": 0, "owner": "personal"},
        {"id": "event_on", "label": "Event beat", "min": 0, "max": 1,
         "initial": 0, "owner": "personal"},
        {"id": "unlock_on", "label": "Unlock beat", "min": 0, "max": 1,
         "initial": 0, "owner": "personal"},
        {"id": "break_on", "label": "Break beat", "min": 0, "max": 1,
         "initial": 0, "owner": "personal"},
        {"id": "effect_on", "label": "Effect beat", "min": 0, "max": 1,
         "initial": 0, "owner": "personal"},
    ]
    for name in attributes:
        resources.append({
            "id": name, "label": name, "min": 0, "max": 99,
            "initial": 0, "owner": "personal",
        })
    opening = construct("open_pool", "Open the pool", [{"op": "pool"}])
    opening["player_action"] = True
    change = construct(
        "change_face", "Change a face",
        [{"op": "face", "resource": "proficiency", "die": dice[0]["id"],
          "index": 0, "attribute": attributes[0] if attributes else "face"}],
        cost=[{"resource": "face_points", "amount": 1}],
    )
    change["player_action"] = True
    procedures = [opening, change]
    cost = max(1, int(rules.get("fist_cost") or 1))
    damage = max(1, int(rules.get("fist_damage") or 1))
    fumble = int(rules.get("fumble_natural") or 1)
    critical = int(rules.get("crit_natural") or 20)
    named = set(attributes)
    fists = [str(attribute) for attribute in (rules.get("fist_attributes") or []) if str(attribute).strip()]
    fists = [name for name in fists if not named or name in named] or list(attributes[:2])
    for attribute in fists:
        name = str(attribute)
        strike = construct(
            f"strike_{name.lower()}", f"Strike with {name}",
            [{"op": "strike", "attribute": name, "damage": damage, "ac": 10,
              "cost": cost, "sides": 20, "auto_hit": critical, "auto_miss": fumble}],
        )
        strike["player_action"] = True
        procedures.append(strike)
    procedures.extend(_study_recall_equip_react(rules, attributes))
    procedures.extend(_clock_hurt_blow())
    procedures.extend(_card_and_bargain(rules, attributes))
    return document(
        procedures,
        revision=REVISION,
        resources=resources,
        tracks=[{"id": "counted_round", "label": "Counted round", "min": 0, "max": 99, "initial": 0}],
        zones=[
            {"id": "pack", "owner": "personal", "initial": []},
            {"id": "hand", "owner": "personal", "initial": []},
            {"id": "offered", "owner": "personal", "initial": []},
            {"id": "journal", "owner": "personal", "initial": []},
            {"id": "closed", "owner": "personal", "initial": []},
        ],
        dice=dice,
        values=[
            {"id": "target", "label": "Difficulty", "type": "number", "initial": 12},
            {"id": "total", "label": "Blow", "type": "number", "initial": 0},
            {"id": "bonus", "label": "Damage bonus", "type": "number", "initial": 0},
            {"id": "sanity_delta", "label": "Sanity toll", "type": "number", "initial": 0},
            {"id": "partial_floor", "label": "Partial floor", "type": "number", "initial": 0},
            {"id": "crit_natural", "label": "Critical face", "type": "number",
             "initial": int(rules.get("crit_natural") or 20)},
            {"id": "fumble_natural", "label": "Fumble face", "type": "number",
             "initial": int(rules.get("fumble_natural") or 1)},
            {"id": "crit_at", "label": "Critical total", "type": "number", "initial": 20},
            {"id": "crit_multiplier", "label": "Critical multiplier", "type": "number",
             "initial": int(rules.get("crit_multiplier") or 2)},
            {"id": "natural", "label": "Natural", "type": "number", "initial": 0},
            {"id": "light_total", "label": "Light", "type": "number", "initial": 0},
            {"id": "sanity_lit", "label": "Lit toll", "type": "number",
             "initial": int((rules.get("env_sanity") or {}).get("lit", 0))},
            {"id": "sanity_dim", "label": "Dim toll", "type": "number",
             "initial": int((rules.get("env_sanity") or {}).get("dim", 0))},
            {"id": "sanity_fog", "label": "Fog toll", "type": "number",
             "initial": int((rules.get("env_sanity") or {}).get("fog", -1))},
            {"id": "sanity_darkness", "label": "Darkness toll", "type": "number",
             "initial": int((rules.get("env_sanity") or {}).get("darkness", -2))},
            {"id": "sanity_pitch", "label": "Pitch toll", "type": "number",
             "initial": int((rules.get("env_sanity") or {}).get("pitch", -3))},
            {"id": "table_total", "label": "Table total", "type": "number", "initial": 0},
            {"id": "base_light", "label": "Place light", "type": "number", "initial": 0},
            {"id": "weather_light", "label": "Weather light", "type": "number", "initial": 0},
            {"id": "has_weather", "label": "Weather layers", "type": "number", "initial": 0},
            {"id": "source_light", "label": "Source light", "type": "number", "initial": 0},
            {"id": "lit_at", "label": "Lit reading", "type": "number", "initial": 1},
            {"id": "light_floor", "label": "Darkest light", "type": "number", "initial": -3},
            {"id": "light_top", "label": "Dim light", "type": "number", "initial": 0},
            {"id": "raw_damage", "label": "Raw damage", "type": "number", "initial": 0},
            {"id": "glance", "label": "Glance", "type": "number", "initial": 0},
            {"id": "mark_aimed", "label": "Aimed mark", "type": "number", "initial": 0},
            {"id": "mark_bonus", "label": "Mark bonus", "type": "number", "initial": 0},
            {"id": "mark_mult_pct", "label": "Mark multiplier", "type": "number", "initial": 100},
        ],
        cards=[{"id": "lantern", "label": "Lantern"}],
    )


def _check_steps(cost_resource: str) -> list:
    return [
        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
        {"op": "set", "name": "natural", "type": "number",
         "value": {"read": "die", "reading": "sum"}},
        {"op": "set", "name": "total", "type": "number", "value": {
            "calc": "sub", "of": [
                {"calc": "add", "of": [
                    {"ref": "natural"},
                    {"ref": "resource.proficiency"},
                ]},
                {"ref": "resource.omen"},
            ],
        }},
        {"op": "compare", "as": "margin", "left": {"ref": "total"},
         "right": {"ref": "value.target"}},
        {"op": "set", "name": "cleared", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
        {"op": "set", "name": "critical", "type": "boolean", "value": {
            "calc": "eq", "of": [{"ref": "natural"}, {"ref": "value.crit_natural"}],
        }},
        {"op": "set", "name": "high", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "total"}, {"ref": "value.crit_at"}],
        }},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "any": [{"ref": "cleared"}, {"ref": "critical"}, {"ref": "high"}],
        }},
    ]


def _placeholder_cost(rules: dict, attributes: list[str]) -> list:
    recall = rules.get("recall_cost") if isinstance(rules.get("recall_cost"), dict) else {}
    if recall:
        name, amount = next(iter(recall.items()))
        if not attributes or str(name) in attributes:
            return [{"resource": str(name), "amount": max(1, int(amount or 1))}]
    if attributes:
        return [{"resource": attributes[0], "amount": 1}]
    return []


def _study_recall_equip_react(rules: dict, attributes: list[str]) -> list:
    study_cost = _placeholder_cost(rules, attributes)
    recall_cost = _placeholder_cost(rules, attributes)
    study = construct(
        "study_mark", "Study the mark",
        _check_steps("") + [
            {"op": "set", "name": "partial", "type": "boolean", "value": {
                "calc": "gte", "of": [
                    {"ref": "total"},
                    {"ref": "value.partial_floor"},
                ],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "sigil", "amount": {"lit": 1}},
                {"op": "adjust", "resource": "face_points", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "sigil", "type": "number", "value": {"ref": "resource.sigil"}},
            {"op": "set", "name": "omen", "type": "number", "value": {"ref": "resource.omen"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "natural", "type": "number"},
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "critical", "type": "boolean"},
            {"name": "partial", "type": "boolean"},
            {"name": "sigil", "type": "number"},
            {"name": "omen", "type": "number"},
        ],
        cost=study_cost or None,
        available={"calc": "eq", "of": [{"ref": "resource.sigil"}, {"lit": 0}]},
    )
    recall = construct(
        "recall_mark", "Recall the mark",
        [
            {"op": "adjust", "resource": "recalled", "amount": {"lit": 1}},
        ],
        cost=recall_cost or None,
        available={"all": [
            {"calc": "eq", "of": [{"ref": "resource.sigil"}, {"lit": 1}]},
            {"calc": "eq", "of": [{"ref": "resource.recalled"}, {"lit": 0}]},
        ]},
    )
    equip = construct(
        "equip", "Equip",
        [
            {"op": "move", "card": "lantern", "from": "pack", "to": "hand"},
            {"op": "adjust", "resource": "delay", "amount": {"lit": 1}},
        ],
    )
    react = construct(
        "react", "React",
        _check_steps("") + [
            {"op": "set", "name": "omen", "type": "number", "value": {"ref": "resource.omen"}},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "natural", "type": "number"},
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "critical", "type": "boolean"},
            {"name": "omen", "type": "number"},
        ],
        cost=study_cost or None,
    )
    for row in (study, recall, equip, react):
        row["player_action"] = True
    return [study, recall, equip, react]


def _card_and_bargain(rules: dict, attributes: list[str]) -> list:
    cost = _placeholder_cost(rules, attributes)
    play = construct(
        "play_card", "Play a card",
        _check_steps("") + [
            {"op": "set", "name": "partial", "type": "boolean", "value": {
                "calc": "gte", "of": [
                    {"ref": "total"},
                    {"ref": "value.partial_floor"},
                ],
            }},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "natural", "type": "number"},
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "critical", "type": "boolean"},
            {"name": "partial", "type": "boolean"},
        ],
        cost=cost or None,
    )
    play_plain = construct(
        "play_card_plain", "Play a card with no check",
        [{"op": "commit"}],
        cost=cost or None,
    )
    bargain = construct(
        "keep_bargain", "Keep the bargain",
        [
            {"op": "move", "card": "lantern", "from": "pack", "to": "offered"},
            {"op": "adjust", "resource": "face_points", "amount": {"lit": 1}},
            {"op": "adjust", "resource": "dice_unlocked", "amount": {"lit": 1}},
        ],
    )
    charge = construct(
        "charge_sanity", "Charge the place",
        [
            {"op": "adjust", "resource": "light_level", "set": {"lit": 0}},
            {"op": "set", "name": "place", "type": "number",
             "value": {"ref": "value.base_light"}},
            {"op": "branch", "when": {"calc": "eq", "of": [
                {"ref": "value.has_weather"}, {"lit": 1},
            ]}, "then": [{"op": "set", "name": "place", "type": "number", "value": {
                "calc": "min", "of": [{"ref": "place"}, {"lit": 0}],
            }}]},
            {"op": "set", "name": "place", "type": "number", "value": {
                "calc": "add", "of": [{"ref": "place"}, {"ref": "value.weather_light"}],
            }},
            {"op": "set", "name": "reading", "type": "number", "value": {
                "calc": "add", "of": [{"ref": "place"}, {"ref": "value.source_light"}],
            }},
            {"op": "branch", "when": {"calc": "gte", "of": [
                {"ref": "place"}, {"ref": "value.lit_at"},
            ]}, "then": [{"op": "set", "name": "reading", "type": "number",
                          "value": {"ref": "value.lit_at"}}],
               "else": [
                   {"op": "set", "name": "reading", "type": "number", "value": {
                       "calc": "min", "of": [{"ref": "reading"}, {"ref": "value.light_top"}],
                   }},
                   {"op": "set", "name": "reading", "type": "number", "value": {
                       "calc": "max", "of": [{"ref": "reading"}, {"ref": "value.light_floor"}],
                   }},
               ]},
            {"op": "adjust", "resource": "light_level", "set": {"ref": "reading"}},
            {"op": "set", "name": "light_total", "type": "number",
             "value": {"ref": "resource.light_level"}},
            {"op": "set", "name": "toll", "type": "number",
             "value": {"ref": "value.sanity_dim"}},
            {"op": "branch", "when": {"calc": "gte", "of": [
                {"ref": "resource.light_level"}, {"lit": 1},
            ]}, "then": [{"op": "set", "name": "toll", "type": "number",
                          "value": {"ref": "value.sanity_lit"}}]},
            {"op": "branch", "when": {"calc": "eq", "of": [
                {"ref": "resource.light_level"}, {"lit": -1},
            ]}, "then": [{"op": "set", "name": "toll", "type": "number",
                          "value": {"ref": "value.sanity_fog"}}]},
            {"op": "branch", "when": {"calc": "eq", "of": [
                {"ref": "resource.light_level"}, {"lit": -2},
            ]}, "then": [{"op": "set", "name": "toll", "type": "number",
                          "value": {"ref": "value.sanity_darkness"}}]},
            {"op": "branch", "when": {"calc": "lte", "of": [
                {"ref": "resource.light_level"}, {"lit": -3},
            ]}, "then": [{"op": "set", "name": "toll", "type": "number",
                          "value": {"ref": "value.sanity_pitch"}}]},
            {"op": "adjust", "resource": "sanity", "amount": {"ref": "toll"}},
        ],
        outputs=[
            {"name": "toll", "type": "number"},
            {"name": "light_total", "type": "number"},
        ],
    )
    deal = construct(
        "deal_damage", "Deal the decided damage",
        [
            {"op": "adjust", "resource": "hp", "amount": {
                "calc": "sub", "of": [{"lit": 0}, {"ref": "value.bonus"}],
            }},
            {"op": "commit"},
        ],
    )
    table = construct(
        "read_table", "Read the attack table",
        [
            {"op": "adjust", "resource": "attack_row", "amount": {
                "calc": "sub", "of": [{"lit": 0}, {"ref": "resource.attack_row"}],
            }},
            {"op": "set", "name": "attack_row", "type": "number",
             "value": {"ref": "resource.attack_row"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "attack_row", "type": "number"}],
    )
    fire = construct(
        "fire_clock", "Fire the due beat",
        [
            {"op": "set", "name": "due_beat", "type": "number", "value": {"lit": 0}},
            {"op": "commit"},
        ],
        outputs=[{"name": "due_beat", "type": "number"}],
    )
    match = construct(
        "match_hurt", "Match hurt faces",
        [
            {"op": "set", "name": "shown_hurt", "type": "number",
             "value": {"ref": "resource.shown_hurt"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "shown_hurt", "type": "number"}],
    )
    preview = construct(
        "preview_blow", "Preview the blow",
        [
            {"op": "set", "name": "fumble", "type": "boolean", "value": {
                "calc": "eq", "of": [{"ref": "value.natural"}, {"ref": "value.fumble_natural"}],
            }},
            {"op": "set", "name": "critical", "type": "boolean", "value": {
                "calc": "eq", "of": [{"ref": "value.natural"}, {"ref": "value.crit_natural"}],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "value.total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "cleared", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "any": [{"ref": "critical"}, {"ref": "cleared"}],
            }},
            {"op": "branch", "when": {"ref": "fumble"}, "then": [
                {"op": "set", "name": "success", "type": "boolean", "value": {"lit": False}},
            ]},
            {"op": "commit"},
        ],
        outputs=[{"name": "success", "type": "boolean"}],
    )
    scale = construct(
        "scale_damage", "Scale the blow",
        [
            {"op": "set", "name": "scaled", "type": "number",
             "value": {"ref": "value.raw_damage"}},
            {"op": "branch", "when": {"calc": "eq", "of": [
                {"ref": "value.mark_aimed"}, {"lit": 1},
            ]}, "then": [
                {"op": "set", "name": "scaled", "type": "number", "value": {
                    "calc": "add", "of": [{"ref": "scaled"}, {"ref": "value.mark_bonus"}],
                }},
                {"op": "branch", "when": {"calc": "eq", "of": [
                    {"ref": "value.mark_mult_pct"}, {"lit": 100},
                ]}, "then": [
                    {"op": "set", "name": "scaled", "type": "number", "value": {"ref": "scaled"}},
                ], "else": [
                    {"op": "set", "name": "scaled", "type": "number", "value": {
                        "calc": "div", "round": "nearest", "of": [
                            {"calc": "mul", "of": [
                                {"ref": "scaled"}, {"ref": "value.mark_mult_pct"},
                            ]},
                            {"lit": 100},
                        ],
                    }},
                    {"op": "branch", "when": {"calc": "lt", "of": [
                        {"ref": "scaled"}, {"lit": 1},
                    ]}, "then": [{"op": "set", "name": "scaled", "type": "number",
                                  "value": {"lit": 1}}]},
                ]},
            ], "else": [
                {"op": "branch", "when": {"calc": "eq", "of": [
                    {"ref": "value.glance"}, {"lit": 1},
                ]}, "then": [
                    {"op": "set", "name": "scaled", "type": "number", "value": {
                        "calc": "half", "round": "floor", "of": [{"ref": "scaled"}],
                    }},
                    {"op": "branch", "when": {"calc": "lt", "of": [
                        {"ref": "scaled"}, {"lit": 1},
                    ]}, "then": [{"op": "set", "name": "scaled", "type": "number",
                                  "value": {"lit": 1}}]},
                ]},
            ]},
            {"op": "adjust", "resource": "scaled_damage", "set": {"ref": "scaled"}},
            {"op": "set", "name": "scaled_damage", "type": "number",
             "value": {"ref": "resource.scaled_damage"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "scaled_damage", "type": "number"}],
    )
    defeat = construct(
        "unlock_defeat", "Unlock the defeat journal",
        [{"op": "commit"}],
    )
    for row in (play, play_plain, bargain, charge, fire, match, preview, deal, table, scale, defeat):
        row["player_action"] = True
    return [play, play_plain, bargain, charge, fire, match, preview, deal, table, scale, defeat]


def _clock_hurt_blow() -> list:
    clock = construct(
        "count_round", "Count the round",
        [{"op": "advance", "track": "counted_round", "amount": 1}],
    )
    hurt = construct(
        "hurt_shown", "Hurt face",
        [{"op": "adjust", "resource": "hp", "amount": {
            "calc": "sub", "of": [{"lit": 0}, {"ref": "resource.shown_hurt"}],
        }}],
        available={"calc": "gte", "of": [{"ref": "resource.shown_hurt"}, {"lit": 1}]},
    )
    stage = construct(
        "stage_blow", "Stage the blow",
        [
            {"op": "roll", "as": "blow", "count": {"lit": 1}, "sides": 20, "mode": "highest"},
            {"op": "set", "name": "face", "type": "number",
             "value": {"read": "blow", "reading": "highest"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "face", "type": "number"}],
    )
    choose = construct(
        "choose_attack", "Choose the attack",
        [
            {"op": "roll", "as": "choice", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "face", "type": "number",
             "value": {"read": "choice", "reading": "sum"}},
            {"op": "commit"},
        ],
        outputs=[{"name": "face", "type": "number"}],
    )
    land = construct(
        "land_blow", "Land the blow",
        [
            {"op": "set", "name": "fumble", "type": "boolean", "value": {
                "calc": "eq", "of": [{"ref": "value.natural"}, {"ref": "value.fumble_natural"}],
            }},
            {"op": "set", "name": "critical", "type": "boolean", "value": {
                "calc": "eq", "of": [{"ref": "value.natural"}, {"ref": "value.crit_natural"}],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "value.total"},
             "right": {"ref": "value.target"}},
            {"op": "set", "name": "cleared", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "any": [{"ref": "critical"}, {"ref": "cleared"}],
            }},
            {"op": "branch", "when": {"ref": "fumble"}, "then": [
                {"op": "set", "name": "success", "type": "boolean", "value": {"lit": False}},
            ]},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "roll", "as": "damage", "count": {"lit": 1}, "sides": 4, "mode": "sum"},
                {"op": "set", "name": "hurt", "type": "number", "value": {
                    "calc": "add", "of": [
                        {"read": "damage", "reading": "sum"},
                        {"ref": "value.bonus"},
                    ],
                }},
                {"op": "branch", "when": {"ref": "critical"}, "then": [
                    {"op": "set", "name": "hurt", "type": "number", "value": {
                        "calc": "mul", "of": [
                            {"ref": "hurt"},
                            {"ref": "value.crit_multiplier"},
                        ],
                    }},
                ]},
            ], "else": [
                {"op": "set", "name": "hurt", "type": "number", "value": {"lit": 0}},
            ]},
            {"op": "adjust", "resource": "hp", "amount": {
                "calc": "sub", "of": [{"lit": 0}, {"ref": "hurt"}],
            }},
            {"op": "commit"},
        ],
        outputs=[
            {"name": "success", "type": "boolean"},
            {"name": "critical", "type": "boolean"},
            {"name": "hurt", "type": "number"},
        ],
    )
    for row in (clock, hurt, stage, choose, land):
        row["player_action"] = True
    return [clock, hurt, stage, choose, land]


def catalog_pin(profile: dict | None = None) -> dict:
    from .procedure_play import pin

    doc = catalog_document(profile)
    return pin(doc, doc["revision"])


def pinned(engine) -> dict | None:
    runtime = getattr(engine.campaign, "runtime", None)
    if not isinstance(runtime, dict):
        return None
    held = runtime.get("dicebound")
    if not isinstance(held, dict) or held.get("kind") != "procedures":
        return None
    if not isinstance(held.get("document"), dict):
        return None
    return held


def owns(spec: dict, engine) -> bool:
    """Whether this table's pin decides the verb."""
    return isinstance(spec, dict) and spec.get("type") in OWNED and pinned(engine) is not None


class _HeldRoller:
    """Stop a command at the first die it asks for. It never supplies a face."""

    def __init__(self, roller):
        self._roller = roller
        self.asked = False

    def __getattr__(self, name):
        return getattr(self._roller, name)

    def roll(self, _formula):
        from .engine import RollParked

        self.asked = True
        raise RollParked()


def dispatch(spec: dict, engine) -> dict | None:
    """Run one owned Dicebound verb. ``None`` leaves the catalog path in place.

    A held table commits a waiting roll before any die is drawn. The verb runs
    up to its first draw, so a refusal is still immediate, and everything it
    staged is put back. Continue runs the same saved command from the start.
    """
    if not owns(spec, engine):
        return None
    if spec["type"] not in WAITS or not getattr(engine, "hold_roll_pause", False):
        return _run(spec, engine)
    from .engine import RollParked
    from .session import _hold_host_state, _restore_campaign, _restore_host_state

    _require_rust(engine)
    before = deepcopy(engine.campaign)
    host = _hold_host_state(engine)
    results = list(engine._results)
    roller, persist = engine.roller, engine.persist
    engine.roller = held = _HeldRoller(roller)
    engine.persist = False
    try:
        routed = _run(spec, engine)
    except Exception:
        if not held.asked:
            raise
    finally:
        engine.roller = roller
        engine.persist = persist
    if not held.asked:
        engine._save()
        return routed
    _restore_campaign(engine.campaign, before)
    _restore_host_state(engine, host)
    engine._results[:] = results
    actor = engine._resolve(spec.get("actor", "pc")).id
    engine._park_roll({
        "kind": "waiting_roll", "route": spec["type"], "actor": actor,
        "name": spec["type"],
        "session": {"pause": {"kind": "waiting_roll", "prompt": "Waiting for the roll",
                              "participant": actor}},
        "resume": {"actor": actor},
        "spec": dict(spec),
    })
    raise RollParked()


def _run(spec: dict, engine) -> dict:
    kind = spec["type"]
    # Catalog verbs refuse a noncombat action while a foe is on the actor.
    # The seated route has to keep that lock, or study and recall slip through.
    engine._require_phase(spec.get("actor", "pc"), kind)
    if kind == "roll_round":
        return _roll_round(spec, engine)
    if kind == "spend_face":
        return _spend_face(spec, engine)
    if kind == "strike":
        return _strike(spec, engine)
    if kind == "study":
        return _study(spec, engine)
    if kind == "recall":
        return _recall(spec, engine)
    if kind == "equip":
        return _equip(spec, engine)
    if kind == "react":
        return _react(spec, engine)
    if kind == "use_ability":
        return _use_ability(spec, engine)
    if kind == "improvise":
        return _improvise(spec, engine)
    if kind == "quilp_bargain":
        return _quilp_bargain(spec, engine)
    return _resolve(spec, engine)


def route_engine(engine, kind: str, spec: dict) -> dict | None:
    """Direct Engine methods on a pinned table use the same seated route."""
    held = dict(spec)
    held["type"] = kind
    routed = dispatch(held, engine)
    if routed is None:
        return None
    out = dict(routed)
    out.pop("ok", None)
    return out


def _require_rust(engine) -> None:
    from . import core_bridge
    from .engine import EngineError
    from .procedure_play import ensure_executor

    if not core_bridge.rust_available():
        raise EngineError("The Rust core is not installed")
    if ensure_executor(engine) != core_bridge.RUST:
        raise EngineError("This campaign is not pinned to the Rust executor")


def _actor_dice(engine, actor: str) -> list[dict]:
    ent = engine._resolve(actor)
    aligned = engine._aligned_dice(ent)
    rules = engine._rules()
    cap = max(1, int(rules.get("face_cap") or 1))
    count = int(rules.get("die_count") or len(aligned) or 0)
    unlocked = int(ent.data.get("dice_unlocked", count) or count)
    dice = []
    for die in aligned[:unlocked]:
        if not isinstance(die, dict):
            continue
        dice.append({
            "id": str(die.get("id") or "die"),
            "cap": cap,
            "faces": [normalise_face(face) for face in (die.get("faces") or [])],
        })
    return dice


def _key(actor: str, name: str) -> str:
    return json.dumps([actor, name])


def _track_key(name: str) -> str:
    return json.dumps(["track", name])


def _read_value(engine, key: str, default: int = 0) -> int:
    values = (engine.campaign.procedure_state or {}).get("values") or {}
    held = values.get(key)
    return int(held) if type(held) is int else default


def _pool_attr(pool: dict, name: str) -> int:
    return int((pool or {}).get(name, 0) or 0)


def _attributes(engine) -> list[str]:
    rules = engine._rules()
    names = rules.get("attributes") or []
    return [str(name) for name in names if str(name).strip()]


def _cost_map(raw) -> dict[str, int]:
    if not isinstance(raw, dict):
        return {}
    return {str(key): int(value) for key, value in raw.items() if str(key).strip()}


def _pay_rows(cost: dict) -> list[dict]:
    return [{"resource": str(name), "amount": max(1, int(amount))}
            for name, amount in cost.items() if int(amount) > 0]


def _ensure_resources(doc: dict, names: list[str]) -> dict:
    resources = list(doc.get("resources") or [])
    have = {str(row.get("id")) for row in resources if isinstance(row, dict)}
    for name in names:
        rid = str(name or "").strip()
        if not rid or rid in have:
            continue
        resources.append({
            "id": rid, "label": rid, "min": 0, "max": 99,
            "initial": 0, "owner": "personal",
        })
        have.add(rid)
    doc["resources"] = resources
    return doc


def _ensure_values(doc: dict, rows: list[dict]) -> dict:
    values = list(doc.get("values") or [])
    have = {str(row.get("id")) for row in values if isinstance(row, dict)}
    for row in rows:
        if row["id"] not in have:
            values.append(row)
            have.add(row["id"])
        else:
            for held in values:
                if isinstance(held, dict) and held.get("id") == row["id"]:
                    held["initial"] = row.get("initial", held.get("initial"))
    doc["values"] = values
    return doc


def _recall_cost(engine, mark: dict | None) -> dict[str, int]:
    from .engine import EngineError

    authored = {}
    if isinstance(mark, dict) and isinstance(mark.get("recall"), dict):
        authored = _cost_map(mark["recall"].get("cost"))
    if not authored:
        authored = _cost_map(engine._rules().get("recall_cost"))
    if not authored:
        raise EngineError("this mark has no authored recall cost")
    return authored


def _seed(engine, actor: str, *, pool: dict | None = None, extra: dict | None = None,
          zones: dict | None = None, feature: str | None = None) -> None:
    ent = engine._resolve(actor)
    state = dict(engine.campaign.procedure_state or {})
    dice = dict(state.get("dice") or {})
    dice[actor] = _actor_dice(engine, actor)
    state["dice"] = dice
    pools = dict(state.get("pool") or {})
    held_pool = dict(pool if pool is not None else (ent.data.get("pool") or {}))
    pools[actor] = held_pool
    state["pool"] = pools
    values = dict(state.get("values") or {})
    values[_key(actor, "face_points")] = int(ent.data.get("face_points") or 0)
    proficiency = ent.data.get("proficiency") or {}
    total = sum(int(proficiency.get(name) or 0) for name in proficiency) if isinstance(proficiency, dict) else 0
    values[_key(actor, "proficiency")] = total
    for name in _attributes(engine):
        values[_key(actor, name)] = _pool_attr(held_pool, name)
    for name, amount in held_pool.items():
        values[_key(actor, str(name))] = int(amount or 0)
    values[_key(actor, "hp")] = int(ent.hp or 0)
    values[_key(actor, "sanity")] = int(ent.data.get("sanity") or 0)
    values[_key(actor, "dice_unlocked")] = int(ent.data.get("dice_unlocked") or 0)
    values[_key(actor, "due_beat")] = 0
    values[_key(actor, "shown_hurt")] = 0
    values[_key(actor, "omen")] = int(engine._omen_penalty(ent) or 0)
    scene_now = engine._scene(ent) or {}
    values[_key(actor, "captain_left")] = 1 if str(scene_now.get("captain") or "") in (
        "left", "escaped", "overboard") else 0
    values[_key(actor, "threat_up")] = 1 if scene_now.get("threat") else 0
    values[_key(actor, "climate_shift")] = 0
    values[_key(actor, "attack_row")] = 0
    values[_key(actor, "light_level")] = 0
    if _key(actor, "scaled_damage") not in values:
        values[_key(actor, "scaled_damage")] = 0
    values[_key(actor, "status_on")] = 0
    values[_key(actor, "event_on")] = 0
    values[_key(actor, "unlock_on")] = 0
    values[_key(actor, "break_on")] = 0
    values[_key(actor, "effect_on")] = 0
    scene = engine._scene(ent) or {}
    mark = str(feature or "")
    seen = [str(i) for i in (scene.get("marks_seen") or [])]
    recalled = [str(i) for i in (scene.get("marks_recalled") or [])]
    values[_key(actor, "sigil")] = 1 if mark and mark in seen else 0
    values[_key(actor, "recalled")] = 1 if mark and mark in recalled else 0
    values[_track_key("counted_round")] = int(scene.get("clock_round") or 0)
    if extra:
        for name, amount in extra.items():
            if name.startswith("track:"):
                values[_track_key(name.split(":", 1)[1])] = int(amount)
            elif name.startswith("value:"):
                continue
            else:
                values[_key(actor, name)] = int(amount)
    state["values"] = values
    if zones is not None:
        state["zones"] = dict(zones)
    engine.campaign.procedure_state = state


def _ready_omen_roll(doc: dict, engine, actor: str, procedure: str) -> dict:
    if not engine._omen_lowest(engine._resolve(actor)):
        return doc
    for row in doc.get("procedures") or []:
        if row.get("id") != procedure:
            continue
        for step in row.get("steps") or []:
            if step.get("op") == "roll" and step.get("as") == "die":
                step["count"] = {"lit": 2}
                step["mode"] = "lowest"
            if step.get("op") == "set" and step.get("name") == "natural":
                step["value"] = {"read": "die", "reading": "lowest"}
    return doc


def _patch_target(doc: dict, target: int) -> dict:
    values = list(doc.get("values") or [])
    found = False
    for row in values:
        if isinstance(row, dict) and row.get("id") == "target":
            row["initial"] = int(target)
            found = True
    if not found:
        values.append({"id": "target", "label": "Difficulty", "type": "number", "initial": int(target)})
    doc["values"] = values
    return doc


def _play(engine, actor: str, procedure: str, *, document: dict | None = None,
          target: str | None = None, command_id=None, enemy=None,
          keep_seat: bool = False) -> dict:
    from .engine import EngineError
    from .procedure_play import TableRunner, _offer_view, _play_rust, _settle
    from .procedures import ProcedureError
    from . import core_bridge

    held = pinned(engine)
    previous = engine.procedure_doc
    held_pause = bool(getattr(engine, "hold_roll_pause", False))
    # These catalog verbs already finish inside the action. Draw now so the
    # writeback can use the receipt.
    engine.hold_roll_pause = False
    engine.procedure_doc = document or held["document"]
    try:
        runner = TableRunner(engine)
        row = runner.procedures.get(procedure)
        if row is None:
            raise EngineError("This campaign pin has no " + procedure)
        if enemy is None:
            return _play_rust(
                engine, runner, actor, procedure, row, command_id, target,
                keep_seat=keep_seat,
            )
        pending = engine.campaign.procedure_state.get("pending")
        runner.ensure_actor(actor)
        view = _offer_view(engine, runner, actor, pending)
        here = view.get("location") or ""
        seats = list(view.get("seats") or [])
        seats.append({
            "id": enemy.id, "name": enemy.name, "kind": enemy.kind,
            "alive": bool(enemy.alive()), "location": here,
            "hidden": bool(enemy.data.get("hidden")),
        })
        view["seats"] = seats
        command = {
            "schema": core_bridge.COMMAND_SCHEMA,
            "type": "play",
            "procedure": procedure,
            "actor": actor,
            "view": view,
            "inputs": {},
            "listeners": runner.listeners,
            "break_after_pay": False,
            "facts": [fact.id for fact in engine.campaign.facts],
            "target": enemy.id,
        }
        if command_id:
            command["id"] = str(command_id)
        runner.external_roller = True
        from .procedure_play import _command_session, _rust_apply
        session = _command_session(engine, runner)
        session["facts"] = sorted(
            fact.id for fact in engine.campaign.facts if actor in (fact.known_by or [])
        )
        try:
            result = _rust_apply(
                engine, session, command, roller=engine.roller,
                hold=bool(getattr(engine, "hold_roll_pause", False)),
            )
        except ProcedureError as exc:
            raise EngineError(str(exc)) from exc
        if result.get("status") != "completed":
            raise EngineError("Action did not resolve")
        return _settle(engine, runner, row, actor, result, core_bridge.RUST, command=command)
    finally:
        engine.procedure_doc = previous
        engine.hold_roll_pause = held_pause


def _written_pool(engine, actor: str) -> dict:
    pool = (engine.campaign.procedure_state or {}).get("pool") or {}
    held = pool.get(actor) if isinstance(pool, dict) else None
    return dict(held) if isinstance(held, dict) else {}


def _written_dice(engine, actor: str) -> list:
    dice = (engine.campaign.procedure_state or {}).get("dice") or {}
    held = dice.get(actor) if isinstance(dice, dict) else None
    return list(held) if isinstance(held, list) else []


def _last_faces(engine) -> list[int]:
    log = engine.campaign.roll_log
    if not log:
        return []
    faces = getattr(log[-1], "dice", None) or getattr(log[-1], "faces", None) or ()
    return [int(face) for face in faces]


def _project_pool(engine, actor: str, seeded: dict | None = None) -> dict:
    """Copy the pool Rust wrote. Attribute costs spend personal resources."""
    pools = (engine.campaign.procedure_state or {}).get("pool")
    held_written = pools.get(actor) if isinstance(pools, dict) else None
    if isinstance(held_written, dict):
        written = dict(held_written)
        if seeded is None or written != dict(seeded):
            return written
    written = _written_pool(engine, actor)
    held = dict(seeded if seeded is not None else written)
    pool = {}
    names = set(held) | set(written)
    for name in names:
        left = _read_value(engine, _key(actor, str(name)), written.get(name, held.get(name, 0)))
        if int(left or 0) > 0:
            pool[str(name)] = int(left)
    return pool


def _project_catalog(engine, actor: str, seeded: dict | None = None) -> None:
    """Catalogue fields are a view of the procedure state Rust just wrote."""
    ent = engine._resolve(actor)
    ent.data["pool"] = _project_pool(engine, actor, seeded)
    written = _written_dice(engine, actor)
    if written:
        by_id = {str(row.get("id")): row for row in written if isinstance(row, dict)}
        restored = []
        for row in engine._aligned_dice(ent):
            current = dict(row)
            held = by_id.get(str(row.get("id")))
            if isinstance(held, dict):
                current["faces"] = [normalise_face(face) for face in held.get("faces") or []]
            restored.append(current)
        if restored:
            ent.data["dice"] = restored
    points = _read_value(engine, _key(actor, "face_points"), int(ent.data.get("face_points") or 0))
    ent.data["face_points"] = points
    values = (engine.campaign.procedure_state or {}).get("values") or {}
    if _key(actor, "sanity") in values:
        ent.data["sanity"] = int(values[_key(actor, "sanity")] or 0)
    if _key(actor, "dice_unlocked") in values:
        ent.data["dice_unlocked"] = int(values[_key(actor, "dice_unlocked")] or 0)
    if _key(actor, "hp") in values:
        ent.data["hp"] = int(values[_key(actor, "hp")] or 0)
    _project_sheet_dice(engine, actor)


def _project_sheet_dice(engine, actor: str) -> None:
    """The catalog sheet shows the dice the pin already holds."""
    ent = engine._resolve(actor)
    held = pinned(engine) or {}
    document = held.get("document") if isinstance(held.get("document"), dict) else {}
    authored = [row for row in (document.get("dice") or []) if isinstance(row, dict) and row.get("id")]
    written = {str(row.get("id")): row for row in _written_dice(engine, actor) if isinstance(row, dict)}
    unlocked = int(ent.data.get("dice_unlocked") or 0)
    if unlocked <= 0:
        return
    sheet = list(engine._aligned_dice(ent))
    have = {str(row.get("id")) for row in sheet if isinstance(row, dict)}
    for row in authored:
        die_id = str(row.get("id"))
        if die_id in have:
            continue
        if len(sheet) >= unlocked:
            break
        faces = (written.get(die_id) or row).get("faces") or []
        sheet.append({
            "id": die_id,
            "faces": [normalise_face(face) for face in faces],
        })
        have.add(die_id)
    if sheet:
        ent.data["dice"] = sheet


def _commit_hp(engine, target: str, new_hp: int, source: str) -> int:
    """Copy the hit points Rust already wrote. Do not subtract again."""
    tgt = engine._resolve(target)
    old = int(tgt.hp or 0)
    new = max(0, int(new_hp))
    if new == old:
        return old
    tgt.data["hp"] = new
    if old > 0 and new <= 0:
        conds = tgt.data.setdefault("conditions", [])
        if "down" not in conds:
            conds.append("down")
        engine._settle_threat()
        if tgt.kind == "enemy":
            pc = next((e for e in engine.campaign.entities.values() if e.kind == "pc"), None)
            if pc is not None:
                enc = str(tgt.data.get("encounter") or "")
                engine._note_enemy_defeated(pc, tgt)
                _unlock_defeat_journal(engine, pc, tgt)
                if enc == "bell-horror":
                    engine._maybe_finish_case(pc, engine.campaign.current_location)
    amount = max(0, old - new)
    engine.record_event("damage", {"target": tgt.id, "amount": amount,
                                   "from": old, "to": new, "source": source})
    engine._results.append({"kind": "damage", "target": target, "amount": amount,
                            "new_hp": new, "source": source})
    if new < old:
        engine.emit_clock_event(
            "stat_below", actor=tgt if tgt.kind == "pc" else None,
            stat="hp", value=new, who="self", entity=tgt.id,
        )
        if tgt.kind == "enemy":
            counts = tgt.data.setdefault("clock_counters", {})
            taken = int(counts.get("attacks_taken") or 0) + 1
            counts["attacks_taken"] = taken
            engine.emit_clock_event("attack", actor=None, role="taken", entity=tgt.id, n=taken)
            engine.emit_clock_event(
                "attack_count", actor=None, role="taken", entity=tgt.id, n=taken,
            )
    if new < old and tgt.kind == "pc" and engine.campaign.ruleset == "dicebound":
        engine._roll_omen(tgt, "omen-physical")
        if new <= 0:
            engine._mark_player_dead(tgt, "hp")
    return new


def _commit_sanity(engine, ent, new_sanity: int, reason: str) -> int:
    """Copy the Sanity Rust already wrote. Do not apply the toll again."""
    old = int(ent.data.get("sanity", 0) or 0)
    new = max(0, int(new_sanity))
    cap = int(ent.data.get("max_sanity", 0) or 0)
    if cap:
        new = min(cap, new)
    if new == old:
        return old
    ent.data["sanity"] = new
    engine.record_event("sanity", {"entity": ent.id, "from": old, "to": new, "reason": reason})
    if new < old:
        engine.emit_clock_event(
            "stat_below", actor=ent if ent.kind == "pc" else None,
            stat="sanity", value=new, who="self", entity=ent.id,
        )
    engine._results.append({"kind": "sanity", "actor": ent.id, "from": old, "to": new,
                            "reason": reason})
    if new < old and ent.kind == "pc" and engine.campaign.ruleset == "dicebound":
        engine._roll_omen(ent, "omen-sanity")
        if new <= 0:
            engine._mark_player_dead(ent, "sanity")
    return new


def _shown_from_pool(engine, actor: str, dice: list) -> list:
    drawn = _last_faces(engine)
    shown = []
    for die, value in zip(dice, drawn):
        faces = die.get("faces") or []
        if not faces:
            continue
        index = (int(value) - 1) % len(faces)
        shown.append({"die": die.get("id", "die"), "value": int(value), "face": dict(faces[index])})
    return shown


def _light_seeds(engine, ent) -> dict:
    """Authored light numbers. The pin combines them into the reading."""
    from . import environment

    status = engine._environment_status()
    weather = engine._environment_weather()
    severity, _vision, _sanity = engine._light_tables()
    base = environment.light_value(status, severity)
    layers = environment._layers(status, weather)
    weather_light = 0
    for layer in layers:
        weather_light += min(0, environment.light_value(layer, severity) or 0)
    ladder = environment._ladder(severity)
    return {
        "base_light": 0 if base is None else int(base),
        "weather_light": int(weather_light),
        "has_weather": 1 if layers else 0,
        "source_light": int(engine._actor_light_tier(ent) or 0),
        "lit_at": int(environment.light_value("lit", ladder) or 1),
        "light_floor": int(-max(ladder.values()) if ladder else 0),
        "light_top": 0,
    }


def _charge_sanity(engine, actor: str) -> None:
    ent = engine._resolve(actor)
    token = int(ent.data.get("round_token", 0) or 0)
    if ent.data.get("env_round") == token:
        return
    status = engine._environment_status()
    tier = engine._actor_light_tier(ent)
    _severity, _vision, sanity_table = engine._light_tables()
    seeds = _light_seeds(engine, ent)
    ent.data["env_round"] = token
    held = pinned(engine)
    doc = deepcopy(held["document"])
    authored = {
        str(row.get("id")): row.get("initial")
        for row in (doc.get("values") or [])
        if isinstance(row, dict)
    }
    table = sanity_table if isinstance(sanity_table, dict) else {}
    def _toll(name: str, fallback: int) -> int:
        held_value = authored.get(name)
        if type(held_value) is int:
            return held_value
        return int(table.get(name.split("_", 1)[-1], fallback))
    _ensure_values(doc, [
        {"id": "base_light", "label": "Place light", "type": "number",
         "initial": seeds["base_light"]},
        {"id": "weather_light", "label": "Weather light", "type": "number",
         "initial": seeds["weather_light"]},
        {"id": "has_weather", "label": "Weather layers", "type": "number",
         "initial": seeds["has_weather"]},
        {"id": "source_light", "label": "Source light", "type": "number",
         "initial": seeds["source_light"]},
        {"id": "lit_at", "label": "Lit reading", "type": "number",
         "initial": seeds["lit_at"]},
        {"id": "light_floor", "label": "Darkest light", "type": "number",
         "initial": seeds["light_floor"]},
        {"id": "light_top", "label": "Dim light", "type": "number",
         "initial": seeds["light_top"]},
        {"id": "sanity_lit", "label": "Lit toll", "type": "number",
         "initial": _toll("sanity_lit", 0)},
        {"id": "sanity_dim", "label": "Dim toll", "type": "number",
         "initial": _toll("sanity_dim", 0)},
        {"id": "sanity_fog", "label": "Fog toll", "type": "number",
         "initial": _toll("sanity_fog", -1)},
        {"id": "sanity_darkness", "label": "Darkness toll", "type": "number",
         "initial": _toll("sanity_darkness", -2)},
        {"id": "sanity_pitch", "label": "Pitch toll", "type": "number",
         "initial": _toll("sanity_pitch", -3)},
    ])
    before = int(ent.data.get("sanity") or 0)
    _seed(engine, actor, extra={"sanity": before, "light_level": 0})
    played = _play(engine, actor, "charge_sanity", document=doc)
    after = _read_value(engine, _key(actor, "sanity"), before)
    outputs = played.get("outputs") if isinstance(played.get("outputs"), dict) else {}
    if int(outputs.get("toll") or 0) == 0 and after == before:
        return
    _commit_sanity(engine, ent, after, f"{status} (light {tier})" if status else "environment")


def _place_beats(engine) -> tuple[object, dict, list]:
    from . import clocks as clocklib

    here = engine.campaign.entities.get(engine.campaign.current_location or "")
    if here is None:
        return None, {}, []
    if here.data.get("clock") and not here.data.get("clocks"):
        here.data["clocks"] = clocklib.legacy_place_clocks(here.data.get("clock"))
    clocks = clocklib.entity_clocks(here.data)
    clock = next((row for row in clocks if str(row.get("shape") or "schedule") == "schedule"), None)
    if clock is None and clocks:
        clock = clocks[0]
    if clock is None:
        return here, {}, []
    runtime = clocklib.runtime_bucket(here.data, str(clock.get("id") or "clock"))
    beats = [dict(beat) for beat in (clock.get("beats") or []) if isinstance(beat, dict)]
    return here, runtime, beats


def _fire_due_beat(engine, actor: str, counted: int) -> str:
    from . import clocks as clocklib

    ent = engine._resolve(actor)
    here, runtime, beats = _place_beats(engine)
    if here is None or not beats:
        engine.emit_clock_event("world_round", actor=ent, place=engine.campaign.current_location)
        return ""
    scene = engine._scene(ent, create=True)
    delay = int(scene.get("captain_delay") or 0)
    cast_at = 0
    for beat in beats:
        verb = str(beat.get("op") or beat.get("do") or "")
        if verb == "cast_off":
            cast_at = int(beat.get("after") or beat.get("after_round") or 0)
            break
    runtime["token"] = int(counted)
    fired = {str(x) for x in (runtime.get("fired") or [])}
    held = pinned(engine)
    doc = deepcopy(held["document"])
    steps = [{"op": "adjust", "resource": "due_beat", "amount": {
        "calc": "sub", "of": [{"lit": 0}, {"ref": "resource.due_beat"}],
    }}]
    for flag in ("status_on", "event_on", "unlock_on", "break_on", "effect_on"):
        steps.append({"op": "adjust", "resource": flag, "set": {"lit": 0}})
    due_rows = []
    for index, beat in enumerate(beats):
        when = int(beat.get("after") or beat.get("after_round") or 0)
        due = when + delay if delay and cast_at and when >= cast_at else when
        op = str(beat.get("op") or beat.get("do") or "note")
        key = f"{when}:{op}"
        due_rows.append((index, key, beat, due))
        value_id = f"beat_due_{index}"
        _ensure_values(doc, [
            {"id": value_id, "label": f"Beat {index}", "type": "number", "initial": due},
            {"id": "counted", "label": "Counted round", "type": "number", "initial": int(counted)},
        ])
        steps.append({
            "op": "compare", "as": f"beat_match_{index}",
            "left": {"ref": "value.counted"},
            "right": {"ref": f"value.{value_id}"},
        })
        then = [{"op": "adjust", "resource": "due_beat", "amount": {"lit": index + 1}}]
        if op == "cast_off":
            then.append({
                "op": "branch",
                "when": {"calc": "eq", "of": [{"ref": "resource.captain_left"}, {"lit": 0}]},
                "then": [{"op": "adjust", "resource": "captain_left", "amount": {"lit": 1}}],
            })
        elif op in ("close_in", "draw", "wake"):
            then.append({
                "op": "branch",
                "when": {"calc": "eq", "of": [{"ref": "resource.threat_up"}, {"lit": 0}]},
                "then": [{"op": "adjust", "resource": "threat_up", "amount": {"lit": 1}}],
            })
        elif op == "climate":
            then.append({"op": "adjust", "resource": "climate_shift", "amount": {"lit": 1}})
        elif op == "status":
            then.append({"op": "adjust", "resource": "status_on", "set": {"lit": 1}})
        elif op == "emit_event":
            then.append({"op": "adjust", "resource": "event_on", "set": {"lit": 1}})
        elif op == "unlock_ability":
            then.append({"op": "adjust", "resource": "unlock_on", "set": {"lit": 1}})
        elif op == "break_item":
            then.append({"op": "adjust", "resource": "break_on", "set": {"lit": 1}})
        elif op == "effect":
            then.append({"op": "adjust", "resource": "effect_on", "set": {"lit": 1}})
        steps.append({
            "op": "branch",
            "when": {"calc": "eq", "of": [{"ref": f"beat_match_{index}"}, {"lit": 0}]},
            "then": then,
        })
    steps.append({"op": "commit"})
    for row in doc["procedures"]:
        if row.get("id") == "fire_clock":
            row["steps"] = steps
            row["outputs"] = [{"name": "due_beat", "type": "number"}]
    _seed(engine, actor, extra={
        "due_beat": 0, "status_on": 0, "event_on": 0,
        "unlock_on": 0, "break_on": 0, "effect_on": 0,
    })
    _play(engine, actor, "fire_clock", document=doc, keep_seat=True)
    chosen = _read_value(engine, _key(actor, "due_beat"), 0)
    said = ""
    if 1 <= chosen <= len(due_rows):
        index, key, beat, _due = due_rows[chosen - 1]
        if key not in fired:
            said = _project_clock_beat(engine, ent, here, beat, scene)
            clocklib.mark_fired(runtime, [key])
    engine.emit_clock_event("world_round", actor=ent, place=engine.campaign.current_location)
    return said


def _project_clock_beat(engine, ent, here, beat: dict, scene: dict) -> str:
    """Copy the mechanical clock result Rust already wrote. The authored line stays."""
    from . import world as worlds

    verb = str(beat.get("op") or beat.get("do") or "note").strip() or "note"
    authored = str(beat.get("text") or "").strip()
    actor = ent.id
    if verb == "cast_off" and _read_value(engine, _key(actor, "captain_left"), 0):
        if engine.captain_state(actor) == "here":
            engine._captain_leaves(scene, "left")
            engine.record_event("remain", {"actor": actor, "captain": "left", "clock": True})
        said = authored or (
            "The skiffman casts off without you. The fog closes over "
            "the gap he left.")
    elif verb in ("close_in", "draw", "wake") and _read_value(engine, _key(actor, "threat_up"), 0):
        if verb != "wake" or not scene.get("threat"):
            engine._raise_threat(scene)
            encounter = str(beat.get("encounter") or "") or None
            if verb == "wake":
                woke = engine.wake_encounter_here(actor)
                said = woke or authored
            else:
                engine._draw_threat(encounter=encounter if verb == "draw" else None)
                said = engine._appearance_line() or authored or (
                    "Something in the fog comes up the slipway."
                    if verb == "close_in"
                    else "Something steps into the place with you.")
        else:
            said = authored
        engine.record_event("remain", {"actor": actor, "threat": True, "clock": True})
    elif verb == "climate" and _read_value(engine, _key(actor, "climate_shift"), 0):
        climate = str(beat.get("climate") or "").strip().lower()
        place = here if here is not None and getattr(here, "kind", None) == "location" else None
        if place is None:
            place = engine.campaign.entities.get(engine.campaign.current_location or "")
        if place is not None and climate:
            if climate in worlds.weather_climates(engine._world_catalog()):
                weather = engine._environment_weather(place)
                if climate not in weather:
                    place.data["weather"] = weather + [climate]
            else:
                place.data["environment"] = climate
                place.data.pop("weather", None)
            engine.record_event("climate", {"place": place.id, "climate": climate, "clock": True})
        said = authored or (f"The air shifts — {climate}." if climate else "")
    elif verb == "status" and _read_value(engine, _key(actor, "status_on"), 0):
        said = engine._run_clock_beat(ent, scene, beat, here)
    elif verb == "emit_event" and _read_value(engine, _key(actor, "event_on"), 0):
        said = engine._run_clock_beat(ent, scene, beat, here)
    elif verb == "unlock_ability" and _read_value(engine, _key(actor, "unlock_on"), 0):
        said = engine._run_clock_beat(ent, scene, beat, here)
    elif verb == "break_item" and _read_value(engine, _key(actor, "break_on"), 0):
        said = engine._run_clock_beat(ent, scene, beat, here)
    elif verb == "effect" and _read_value(engine, _key(actor, "effect_on"), 0):
        said = engine._run_clock_beat(ent, scene, beat, here)
    else:
        said = authored
        if said:
            engine.record_fact("character", said, [actor])
    row = {
        "kind": "clock",
        "clock": said,
        "line": said,
        "note": said,
        "owner": getattr(here, "id", None),
        "op": verb,
        "sfx": str(beat.get("stinger") or beat.get("sfx") or "").strip() or None,
        "event_id": f"clock:{getattr(here, 'id', '')}:{verb}",
    }
    engine._results.append(row)
    return said


def _match_hurt(engine, actor: str, shown: list) -> int:
    ent = engine._resolve(actor)
    hurt = [item for item in (ent.data.get("hurt_faces") or []) if isinstance(item, dict)]
    if not shown or not hurt:
        return 0
    held = pinned(engine)
    doc = deepcopy(held["document"])
    steps = []
    _ensure_resources(doc, ["shown_hurt"])
    names = []
    for face_info in shown:
        names.append(str(face_info.get("die") or ""))
    for item in hurt:
        names.append(str(item.get("die") or ""))
    encoded = {}
    for name in names:
        if name not in encoded:
            encoded[name] = len(encoded) + 1
    steps.append({"op": "adjust", "resource": "shown_hurt", "amount": {
        "calc": "sub", "of": [{"lit": 0}, {"ref": "resource.shown_hurt"}],
    }})
    for shown_index, face_info in enumerate(shown):
        shown_die = encoded.get(str(face_info.get("die") or ""), 0)
        shown_face = int(face_info.get("value", 0)) - 1
        for hurt_index, item in enumerate(hurt):
            die_id = f"shown_die_{shown_index}_{hurt_index}"
            face_id = f"shown_face_{shown_index}_{hurt_index}"
            hurt_die = f"hurt_die_{shown_index}_{hurt_index}"
            hurt_face = f"hurt_face_{shown_index}_{hurt_index}"
            _ensure_values(doc, [
                {"id": die_id, "label": die_id, "type": "number", "initial": shown_die},
                {"id": face_id, "label": face_id, "type": "number", "initial": shown_face},
                {"id": hurt_die, "label": hurt_die, "type": "number",
                 "initial": encoded.get(str(item.get("die") or ""), 0)},
                {"id": hurt_face, "label": hurt_face, "type": "number",
                 "initial": int(item.get("index", -1))},
            ])
            steps.append({
                "op": "branch",
                "when": {"all": [
                    {"calc": "eq", "of": [{"ref": f"value.{die_id}"}, {"ref": f"value.{hurt_die}"}]},
                    {"calc": "eq", "of": [{"ref": f"value.{face_id}"}, {"ref": f"value.{hurt_face}"}]},
                ]},
                "then": [{"op": "adjust", "resource": "shown_hurt", "amount": {"lit": 1}}],
            })
    steps.append({"op": "set", "name": "shown_hurt", "type": "number",
                  "value": {"ref": "resource.shown_hurt"}})
    steps.append({"op": "commit"})
    for row in doc["procedures"]:
        if row.get("id") == "match_hurt":
            row["steps"] = steps
    _seed(engine, actor, extra={"shown_hurt": 0})
    _play(engine, actor, "match_hurt", document=doc)
    return _read_value(engine, _key(actor, "shown_hurt"), 0)


def _count_clock(engine, actor: str, tick_clock: bool) -> str:
    ent = engine._resolve(actor)
    ent.data["round_token"] = int(ent.data.get("round_token", 0) or 0) + 1
    ent.data.pop("chase_left", None)
    ent.data.pop("chase_round", None)
    _charge_sanity(engine, actor)
    if not tick_clock:
        return ""
    _seed(engine, actor)
    _play(engine, actor, "count_round", keep_seat=True)
    counted = _read_value(engine, _track_key("counted_round"), 0)
    scene = engine._scene(ent, create=True)
    scene["clock_round"] = counted
    said = _fire_due_beat(engine, actor, counted)
    here, runtime, _beats = _place_beats(engine)
    if here is not None and getattr(here, "kind", None) == "location":
        scene["clock_fired"] = list(runtime.get("fired") or [])
        ent.data["clock_round"] = int(counted)
    return said


def _stage_face(engine, actor: str, foe, command_id=None) -> tuple[int, list[int]]:
    from .rulings import die_kind

    held = pinned(engine)
    doc = deepcopy(held["document"])
    tier = str(foe.data.get("tier") or "").strip().lower()
    boss = tier == "boss"
    look = die_kind(engine._rules(), "boss" if boss else "enemy")
    sides = max(2, int(look.get("sides") or 20))
    count = 2 if boss else max(1, int(look.get("count") or 1))
    keep = "highest" if boss else str(look.get("keep") or "all").lower()
    mode = "highest" if keep == "highest" or count > 1 else (
        "lowest" if keep == "lowest" else "sum"
    )
    reading = "highest" if mode == "highest" else ("lowest" if mode == "lowest" else "sum")
    for row in doc["procedures"]:
        if row.get("id") == "stage_blow":
            row["steps"][0]["sides"] = sides
            row["steps"][0]["count"] = {"lit": count}
            row["steps"][0]["mode"] = mode
            row["steps"][1]["value"] = {"read": "blow", "reading": reading}
    _seed(engine, actor)
    _play(engine, actor, "stage_blow", document=doc, command_id=command_id)
    if engine.campaign.roll_log:
        engine.campaign.roll_log[-1].actor = foe.id
        engine.campaign.roll_log[-1].purpose = f"{foe.name} attacks"
    faces = _last_faces(engine)
    if not faces:
        return 0, []
    if mode == "highest":
        natural = max(faces)
    elif mode == "lowest":
        natural = min(faces)
    else:
        natural = faces[0]
    return natural, faces


def _choice_face(engine, actor: str, sides: int, foe=None) -> int:
    held = pinned(engine)
    doc = deepcopy(held["document"])
    for row in doc["procedures"]:
        if row.get("id") == "choose_attack":
            row["steps"][0]["sides"] = max(2, int(sides))
    _seed(engine, actor)
    _play(engine, actor, "choose_attack", document=doc)
    if foe is not None and engine.campaign.roll_log:
        engine.campaign.roll_log[-1].actor = foe.id
        engine.campaign.roll_log[-1].purpose = f"{foe.name} chooses an attack"
    faces = _last_faces(engine)
    return faces[0] if faces else 0


def _span_of(raw, key: str):
    if key == "range":
        from . import attacks as attacks_mod
        return attacks_mod.parse_range(raw)
    text = str(raw or "").strip()
    match = re.match(r"(\d+)\s*[–-]\s*(\d+)$", text)
    if match:
        return int(match.group(1)), int(match.group(2))
    if re.match(r"^\d+$", text):
        number = int(text)
        return number, number
    return None


def _pin_table_row(engine, actor: str, table: list, total: int, *, key: str):
    if not table:
        return None
    held = pinned(engine)
    doc = deepcopy(held["document"])
    _ensure_values(doc, [
        {"id": "table_total", "label": "Table total", "type": "number", "initial": int(total)},
    ])
    steps = [{"op": "adjust", "resource": "attack_row", "amount": {
        "calc": "sub", "of": [{"lit": 0}, {"ref": "resource.attack_row"}],
    }}]
    for index, row in enumerate(table):
        span = _span_of(row.get(key), key)
        if span is None:
            continue
        steps.append({
            "op": "branch",
            "when": {"all": [
                {"calc": "gte", "of": [{"ref": "value.table_total"}, {"lit": span[0]}]},
                {"calc": "lte", "of": [{"ref": "value.table_total"}, {"lit": span[1]}]},
            ]},
            "then": [{"op": "adjust", "resource": "attack_row", "amount": {"lit": index + 1}}],
        })
    steps.append({"op": "set", "name": "attack_row", "type": "number",
                  "value": {"ref": "resource.attack_row"}})
    steps.append({"op": "commit"})
    for row in doc["procedures"]:
        if row.get("id") == "read_table":
            row["steps"] = steps
            row["outputs"] = [{"name": "attack_row", "type": "number"}]
    _seed(engine, actor, extra={"attack_row": 0})
    _play(engine, actor, "read_table", document=doc)
    chosen = _read_value(engine, _key(actor, "attack_row"), 0)
    if 1 <= chosen <= len(table):
        return dict(table[chosen - 1])
    return None


def _preview_blow(engine, actor: str, total: int, ac: int, natural: int | None = None) -> bool:
    held = pinned(engine)
    doc = deepcopy(held["document"])
    face = int(natural if natural is not None else total)
    _ensure_values(doc, [
        {"id": "total", "label": "Blow", "type": "number", "initial": int(total)},
        {"id": "natural", "label": "Natural", "type": "number", "initial": face},
    ])
    _patch_target(doc, int(ac))
    _seed(engine, actor)
    played = _play(engine, actor, "preview_blow", document=doc)
    return bool(played.get("hit"))


def _pending_from_face(engine, actor_ent, foe, natural: int, faces: list[int] | None = None) -> dict:
    from .rulings import die_kind
    from .state import new_id

    to_hit = int(foe.data.get("to_hit", 0) or 0)
    tier = str(foe.data.get("tier") or "").strip().lower()
    boss = tier == "boss"
    look = die_kind(engine._rules(), "boss" if boss else "enemy")
    ac = int(actor_ent.data.get("ac", 10) or 10)
    damage = foe.data.get("damage")
    attack_name = ""
    attack_line = ""
    attack_extra: dict = {}
    attack_id = None
    attack_pick = None
    chosen = None
    drawn = list(faces or [natural])
    table_total = sum(drawn) if drawn else natural
    if boss:
        table = [row for row in (foe.data.get("attack_table") or []) if isinstance(row, dict)]
        row = _pin_table_row(engine, actor_ent.id, table, table_total, key="band")
        if row is not None:
            if row.get("damage") is not None:
                damage = row.get("damage")
            attack_name = str(row.get("name") or "").strip()
            attack_line = str(row.get("line") or "").strip()
            if row.get("sanity") is not None:
                attack_extra["sanity"] = int(row.get("sanity") or 0)
    attacks = foe.data.get("attacks")
    if isinstance(attacks, list) and attacks:
        from . import attacks as attacks_mod
        rule = foe.data.get("attack_choice")
        sides = attacks_mod.choice_sides(foe.data) if isinstance(rule, dict) else None
        if sides is None:
            first = next((a for a in attacks if isinstance(a, dict)), None)
            chosen = (first, None) if len(attacks) == 1 and first else None
        else:
            face = _choice_face(engine, actor_ent.id, sides, foe)
            table = [row for row in (rule.get("table") or []) if isinstance(row, dict)]
            picked_row = _pin_table_row(engine, actor_ent.id, table, face, key="range")
            if picked_row is not None:
                row_index = table.index(picked_row)
                attack_id = str(picked_row.get("attack") or picked_row.get("id") or "")
                attack = next(
                    (a for a in attacks if isinstance(a, dict) and str(a.get("id") or "") == attack_id),
                    None,
                )
                if attack is None:
                    attack = next((a for a in attacks if isinstance(a, dict)), None)
                span = attacks_mod.parse_range(picked_row.get("range")) or (face, face)
                if attack is not None:
                    rec = engine.campaign.roll_log[-1] if engine.campaign.roll_log else None
                    if rec is not None:
                        rec.outcome = str(attack.get("name") or attack.get("id") or "")
                    chosen = attack, {
                        "die": attacks_mod.die_label(sides),
                        "sides": sides,
                        "face": face,
                        "dice": [face],
                        "row": row_index,
                        "range": [span[0], span[1]],
                        "attack_id": str(attack.get("id") or ""),
                        "attack_name": str(attack.get("name") or attack.get("id") or ""),
                        "damage": attack.get("damage"),
                        "roll_id": getattr(rec, "id", None),
                    }
    if chosen is not None:
        attack, attack_pick = chosen
        attack_id = str(attack.get("id") or "") or None
        if attack.get("damage"):
            damage = attack.get("damage")
        attack_name = str(attack.get("name") or attack_id or "").strip()
        attack_line = str(attack.get("line") or "").strip()
        if attack.get("sanity") is not None:
            attack_extra["sanity"] = int(attack.get("sanity") or 0)
    pending = {
        "id": new_id("atk"),
        "attacker": foe.id,
        "attacker_name": foe.name,
        "target": actor_ent.id,
        "d20": natural,
        "dice": drawn,
        "tier": tier or None,
        "die": "boss" if boss else "enemy",
        "die_label": str(look.get("label") or ("Boss Die" if boss else "Enemy Die")),
        "to_hit": to_hit,
        "total": natural + to_hit,
        "table_total": table_total if boss else None,
        "ac": ac,
        "defence": 0,
        "effective_ac": ac,
        "would_hit": _preview_blow(engine, actor_ent.id, natural + to_hit, ac),
        "used": [],
        "damage": damage,
        "attack_id": attack_id,
        "attack_name": attack_name or None,
        "attack_line": attack_line or None,
        "attack_extra": attack_extra or None,
        "attack_choice": attack_pick,
        "reactions": [dict(r) for r in (actor_ent.data.get("reactions") or [])],
    }
    engine._ensure_fight(actor_ent)
    actor_ent.data["pending_attack"] = pending
    if actor_ent.kind == "pc":
        engine._note_enemy_attack(actor_ent, foe)
    engine.record_event("attack_pending", {"actor": actor_ent.id, **pending})
    return pending


def _open_enemy_blows(engine, actor_ent) -> dict | None:
    if engine.campaign.ruleset != "dicebound":
        return None
    scene = engine._scene(actor_ent)
    if not scene.get("threat"):
        return None
    hold = int(scene.get("attack_from_round") or 0)
    token = int(actor_ent.data.get("round_token", 0) or 0)
    if hold and token < hold:
        return None
    if actor_ent.data.get("pending_attack"):
        return None
    if actor_ent.kind == "pc":
        engine._journal_see_enemies_here(actor_ent)
    foes = engine._living_foes_here(actor_ent)
    skips: list = []
    attackers: list = []
    for foe in foes:
        reason = engine._enemy_attack_skip_reason(foe)
        if reason:
            skip = {"attacker": foe.id, "attacker_name": foe.name, "reason": reason}
            skips.append(skip)
            engine.record_event("enemy_skip", {"actor": actor_ent.id, **skip})
        else:
            attackers.append(foe)
    for foe in foes:
        engine._tick_enemy_statuses(foe)
    if not attackers:
        actor_ent.data.pop("pending_attack_queue", None)
        return {"pending_attack": None, "queue": [], "skips": skips}
    first, rest = attackers[0], attackers[1:]
    actor_ent.data["pending_attack_queue"] = [f.id for f in rest]
    face, drawn = _stage_face(engine, actor_ent.id, first)
    pending = _pending_from_face(engine, actor_ent, first, face, drawn)
    return {
        "pending_attack": pending,
        "queue": list(actor_ent.data.get("pending_attack_queue") or []),
        "skips": skips,
    }


def _roll_round(spec: dict, engine) -> dict:
    from .engine import PendingAttackError

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    if ent.data.get("pending_attack"):
        raise PendingAttackError(actor)
    tick_clock = spec.get("tick_clock", True)
    if tick_clock is not True and tick_clock is not False:
        tick_clock = True
    _require_rust(engine)
    started = len(engine._results)
    dice = _actor_dice(engine, actor)
    _seed(engine, actor, pool={})
    _play(engine, actor, "open_pool", command_id=spec.get("command_id"))
    pool = _written_pool(engine, actor)
    shown = _shown_from_pool(engine, actor, dice)
    _project_catalog(engine, actor)
    pool = dict(_written_pool(engine, actor) or pool)
    ent.data["pool"] = dict(pool)
    engine._reset_reactions(ent)
    ent.data["pool_at_roll"] = dict(pool)
    hurt_n = _match_hurt(engine, actor, shown)
    if hurt_n:
        _seed(engine, actor, extra={"shown_hurt": hurt_n, "hp": int(ent.hp or 0)})
        before = int(ent.hp or 0)
        _play(engine, actor, "hurt_shown")
        after = _read_value(engine, _key(actor, "hp"), before)
        if after != before:
            _commit_hp(engine, ent.id, after, "the hurt face")
    engine.record_event("roll_round", {"actor": ent.id, "shown": shown, "pool": dict(pool)})
    rolled = {"kind": "roll_round", "actor": actor, "shown": shown, "pool": dict(pool)}
    engine._results.append(rolled)
    was_fighting = bool(engine._scene(ent).get("threat"))
    prior_round = int(engine._scene(ent).get("combat_round") or 0)
    clock = _count_clock(engine, actor, bool(tick_clock))
    if clock:
        rolled["clock"] = clock
    scene = engine._scene(ent, create=True)
    if was_fighting and scene.get("threat"):
        scene["combat_round"] = max(1, prior_round) + 1
        rolled["combat_round"] = scene["combat_round"]
        engine.emit_clock_event("combat_round", actor=ent, place=engine.campaign.current_location)
    if scene.get("threat"):
        opened = _open_enemy_blows(engine, ent)
        if opened:
            if opened.get("pending_attack"):
                rolled["pending_attack"] = opened["pending_attack"]
            if opened.get("queue"):
                rolled["pending_attack_queue"] = opened["queue"]
            if opened.get("skips"):
                rolled["enemy_skips"] = opened["skips"]
    engine._save()
    out = {"ok": True, "kind": "roll_round", "actor": actor,
           "pool": pool, "shown": shown, "clock": rolled.get("clock") or ""}
    if rolled.get("combat_round"):
        out["combat_round"] = rolled["combat_round"]
    if rolled.get("pending_attack"):
        out["pending_attack"] = rolled["pending_attack"]
    if rolled.get("pending_attack_queue"):
        out["pending_attack_queue"] = rolled["pending_attack_queue"]
    if rolled.get("enemy_skips"):
        out["enemy_skips"] = rolled["enemy_skips"]
    toll = next((row for row in reversed(engine._results[started:]) if row.get("kind") == "sanity"), None)
    if toll:
        out["sanity_from"] = toll.get("from")
        out["sanity_to"] = toll.get("to")
    return out


def _die_index(dice: list, die) -> int | None:
    if isinstance(die, int) or (isinstance(die, str) and str(die).isdigit()):
        index = int(die)
        return index if 0 <= index < len(dice) else None
    want = str(die or "").strip().lower()
    for index, row in enumerate(dice):
        if str((row or {}).get("id") or "").lower() == want:
            return index
    return None


def _spend_face(spec: dict, engine) -> dict:
    from .engine import EngineError

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    if engine.campaign.ruleset != "dicebound":
        raise EngineError("face-points belong to the dicebound ruleset")
    points = int(ent.data.get("face_points", 0) or 0)
    if points < 1:
        raise EngineError("you have no face-points to spend")
    rules = engine._rules()
    attr = canonical_attribute(spec.get("attribute"), rules)
    aligned = list(engine._aligned_dice(ent))
    count = int(rules.get("die_count") or len(aligned) or 0)
    unlocked = int(ent.data.get("dice_unlocked", count) or count)
    die_index = _die_index(aligned, spec.get("die", 0))
    if die_index is None:
        raise EngineError("no such die")
    if die_index >= unlocked:
        raise EngineError("that die is still locked")
    face_index = int(spec.get("face", 0))
    faces = list((aligned[die_index] or {}).get("faces") or [])
    if not (0 <= face_index < len(faces)):
        raise EngineError("no such face")
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    die_id = str(aligned[die_index].get("id") or "")
    for row in doc["procedures"]:
        if row.get("id") == "change_face":
            row["steps"][0]["die"] = die_id
            row["steps"][0]["index"] = face_index
            row["steps"][0]["attribute"] = attr
    _seed(engine, actor)
    _play(engine, actor, "change_face", document=doc, command_id=spec.get("command_id"))
    _project_catalog(engine, actor)
    restored = list(ent.data.get("dice") or aligned)
    engine._sync_proficiency(ent)
    face_now = normalise_face((restored[die_index].get("faces") or [])[face_index])
    hurt = [
        item for item in (ent.data.get("hurt_faces") or [])
        if not (str(item.get("die")) == die_id and int(item.get("index", -1)) == face_index)
    ]
    ent.data["hurt_faces"] = hurt
    out = {
        "kind": "spend_face",
        "actor": ent.id,
        "die": die_id,
        "die_index": die_index,
        "face": face_index,
        "attribute": attr,
        "face_now": dict(face_now),
        "face_points": ent.data["face_points"],
        "proficiency": dict(ent.data["proficiency"]),
    }
    engine.record_event("face_point_spent", out)
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _strike(spec: dict, engine) -> dict:
    from .engine import EngineError, PendingAttackError, UnaffordableError

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    if ent.data.get("pending_attack"):
        raise PendingAttackError(actor)
    target = spec.get("target")
    if not target:
        raise EngineError("no target")
    foe, aim_point = engine._resolve_combat_aim(ent, target)
    rules = engine._rules()
    names = [str(name) for name in (rules.get("fist_attributes") or [])]
    cost = int(rules.get("fist_cost", 1))
    pool = dict(ent.data.get("pool") or {})
    attr = str(spec.get("attribute") or "").strip()
    if attr:
        attr = attr[:1].upper() + attr[1:].lower()
    canonical = {name.lower(): name for name in names}
    if attr.lower() in canonical:
        attr = canonical[attr.lower()]
    if attr not in names:
        attr = next((name for name in names if int(pool.get(name, 0) or 0) >= cost), "")
    if not attr or int(pool.get(attr, 0) or 0) < cost:
        raise UnaffordableError(actor, "fists", "strike",
                                [" or ".join(f"{name} x{cost}" for name in names)])
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    ac = int(foe.ac or 0)
    if aim_point is not None:
        ac = max(1, ac + int(aim_point.get("ac_mod") or 0))
    to_hit = int(rules.get("fist_to_hit", 0) or 0)
    threshold = max(1, ac - to_hit)
    raw_damage = max(1, int(rules.get("fist_damage", 1)))
    scaled, glancing = _scale_on_pin(engine, actor, raw_damage, foe, aim_point)
    procedure = f"strike_{attr.lower()}"
    for row in doc["procedures"]:
        if row.get("id") == procedure:
            row["steps"][0]["ac"] = threshold
            row["steps"][0]["damage"] = max(0, int(scaled))
            row["steps"][0]["cost"] = max(1, cost)
            row["steps"][0]["auto_hit"] = int(rules.get("crit_natural") or 20)
            row["steps"][0]["auto_miss"] = int(rules.get("fumble_natural") or 1)
    _seed(engine, actor, pool=pool)
    before_wounds = int(((engine.campaign.procedure_state or {}).get("wounds") or {}).get(foe.id) or 0)
    played = _play(
        engine, actor, procedure, document=doc, target=foe.id,
        command_id=spec.get("command_id"), enemy=foe,
    )
    _project_catalog(engine, actor, pool)
    after_wounds = int(((engine.campaign.procedure_state or {}).get("wounds") or {}).get(foe.id) or 0)
    hit = bool(played.get("hit")) or after_wounds > before_wounds
    faces = _last_faces(engine)
    natural = faces[0] if faces else 0
    damage = 0
    mark_hit = {}
    if hit:
        damage = max(0, after_wounds - before_wounds)
        if damage:
            after = _write_foe_hp(engine, actor, foe, damage)
            _commit_hp(engine, foe.id, after, f"{ent.name}'s fist")
        mark_hit = engine._apply_mark_on_hit(ent, foe, aim_point)
    if foe.alive():
        engine._ensure_fight(ent)
    clock = _count_clock(engine, actor, True)
    payload = {"actor": ent.id, "target": foe.id, "attribute": attr,
               "cost": {attr: cost}, "d20": natural, "ac": ac, "hit": hit,
               "critical": False, "damage": damage}
    if aim_point is not None:
        payload["weak_point"] = str(aim_point.get("id") or aim_point.get("name") or "")
    if glancing:
        payload["glancing"] = True
    if mark_hit:
        payload["mark_effect"] = mark_hit
    if clock:
        payload["clock"] = clock
    engine.record_event("strike", payload)
    out = {"kind": "strike", **payload}
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _mark_feature(engine, feature: str):
    from .engine import EngineError

    match = engine._match_feature(feature)
    if match is None:
        raise EngineError("there is no such place")
    return match


def _study(spec: dict, engine) -> dict:
    from .engine import EngineError, UnaffordableError, affordability_gaps

    actor = spec.get("actor", "pc")
    feature = str(spec.get("feature") or "").strip()
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    scene = engine._scene(ent, create=True)
    if not feature:
        raise EngineError("name the mark to study")
    match = _mark_feature(engine, feature)
    fid = str(match.get("id") or "")
    seen = {str(i) for i in (scene.get("features") or [])}
    if fid not in seen:
        raise EngineError("you have not made that out")
    mark = match.get("mark") if isinstance(match.get("mark"), dict) else None
    if not mark:
        raise EngineError("there is no mark to study")
    known = [str(i) for i in (scene.get("marks_seen") or [])]
    seen_line = str((mark.get("prose") or {}).get("seen") or "").strip() or (
        "The mark is cut into the wax. The lid stays sealed.")
    if fid in known:
        note = seen_line
        payload = {"actor": ent.id, "feature": fid, "note": note,
                   "revealed": True, "already": True}
        engine.record_fact("character", note, [ent.id])
        engine.record_event("study", payload)
        out = {"kind": "study", **payload}
        engine._results.append(out)
        engine._save()
        return {"ok": True, **out}
    cost = _cost_map(mark.get("cost"))
    if not cost:
        raise EngineError("this mark has no authored study cost")
    pool = dict(ent.data.get("pool") or {})
    missing = affordability_gaps(pool, cost)
    if missing:
        raise UnaffordableError(ent.id, fid or "the mark", "study", missing)
    check = mark.get("check") if isinstance(mark.get("check"), dict) else None
    if not check:
        raise EngineError("this mark has no authored study check")
    partial = check.get("partial", 0)
    partial = 3 if partial is True else (0 if partial is None else int(partial or 0))
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    built = engine._build_gate(ent, None, check, cost)
    prof = int(built.proficiency)
    dc = int(built.effective_dc)
    floor = dc - partial if partial else dc + 1
    _patch_target(doc, dc)
    _ensure_values(doc, [
        {"id": "partial_floor", "label": "Partial floor", "type": "number", "initial": floor},
    ])
    _ready_omen_roll(doc, engine, actor, "study_mark")
    _ensure_resources(doc, list(cost))
    extra = {"proficiency": prof, "sigil": 0}
    for name, amount in cost.items():
        extra[name] = _pool_attr(pool, name)
    for row in doc["procedures"]:
        if row.get("id") == "study_mark":
            row["cost"] = _pay_rows(cost)
    _seed(engine, actor, extra=extra, feature=fid)
    played = _play(engine, actor, "study_mark", document=doc, command_id=spec.get("command_id"))
    _project_catalog(engine, actor, pool)
    outputs = played.get("outputs") if isinstance(played.get("outputs"), dict) else {}
    natural = int(outputs.get("natural") or played.get("roll") or (_last_faces(engine) or [0])[0])
    if "total" not in outputs:
        raise EngineError("the pin did not write the check total")
    total = int(outputs["total"])
    omen = int(outputs["omen"]) if "omen" in outputs else _read_value(engine, _key(actor, "omen"), 0)
    revealed = bool(played.get("hit"))
    critical = bool(outputs.get("critical")) or (revealed and total >= 20)
    partial_hit = (not revealed) and bool(outputs.get("partial"))
    miss_line = str((mark.get("prose") or {}).get("miss") or "").strip() or (
        "Whatever is scored there will not resolve.")
    if revealed:
        known.append(fid)
        scene["marks_seen"] = known
        note = seen_line
    else:
        note = miss_line
    engine.record_fact("character", note, [ent.id])
    gate = built.breakdown(natural)
    gate["omen"] = omen
    gate["total"] = total
    gate["outcome"] = (
        "crit" if critical else
        "success" if revealed else
        "partial" if partial_hit else
        "fail"
    )
    payload = {"actor": ent.id, "feature": fid, "note": note,
               "revealed": revealed, "cost": cost, "gate": gate,
               "result": gate["outcome"]}
    engine.record_event("study", payload)
    out = {"kind": "study", **payload}
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _recall(spec: dict, engine) -> dict:
    from .engine import EngineError, UnaffordableError

    actor = spec.get("actor", "pc")
    feature = str(spec.get("feature") or "").strip()
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    scene = engine._scene(ent, create=True)
    if not feature:
        raise EngineError("name the mark to recall")
    match = _mark_feature(engine, feature)
    fid = str(match.get("id") or "")
    known = [str(i) for i in (scene.get("marks_seen") or [])]
    if fid not in known:
        raise EngineError("you have not made the mark out")
    recalled = [str(i) for i in (scene.get("marks_recalled") or [])]
    if fid in recalled:
        note = "You already wrote down where you had seen that mark."
        payload = {"actor": ent.id, "feature": fid, "note": note, "already": True}
        engine.record_fact("character", note, [ent.id])
        engine.record_event("recall", payload)
        out = {"kind": "recall", **payload}
        engine._results.append(out)
        engine._save()
        return {"ok": True, **out}
    pool = dict(ent.data.get("pool") or {})
    mark = match.get("mark") if isinstance(match.get("mark"), dict) else None
    cost = _recall_cost(engine, mark)
    from .engine import affordability_gaps
    missing = affordability_gaps(pool, cost)
    if missing:
        raise UnaffordableError(ent.id, fid or "the mark", "recall", missing)
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    _ensure_resources(doc, list(cost))
    extra = {"sigil": 1, "recalled": 0}
    for name in cost:
        extra[name] = _pool_attr(pool, name)
    unlocks = _recall_journal_rows(engine, ent)
    already = [str(i) for i in (ent.data.get("journal_unlocked") or [])]
    closed = [jid for jid, _feature in unlocks if jid not in already]
    cards = [{"id": cid, "label": cid} for cid in sorted(set(closed + already))]
    if cards:
        have = {str(c.get("id")) for c in (doc.get("cards") or []) if isinstance(c, dict)}
        doc["cards"] = list(doc.get("cards") or []) + [row for row in cards if row["id"] not in have]
    features = []
    for _jid, feature_name in unlocks:
        if feature_name not in features:
            features.append(feature_name)
    recall_code = features.index(fid) + 1 if fid in features else 0
    _ensure_values(doc, [
        {"id": "recall_feature", "label": "Recall feature", "type": "number",
         "initial": recall_code},
    ])
    extra["value:recall_feature"] = recall_code
    for row in doc["procedures"]:
        if row.get("id") == "recall_mark":
            row["cost"] = _pay_rows(cost)
            steps = list(row.get("steps") or [])
            for jid, feature_name in unlocks:
                if jid not in closed:
                    continue
                code = features.index(feature_name) + 1
                steps.append({
                    "op": "branch",
                    "when": {"calc": "eq", "of": [
                        {"ref": "value.recall_feature"}, {"lit": code},
                    ]},
                    "then": [{"op": "move", "card": jid, "from": "closed", "to": "journal"}],
                })
            row["steps"] = steps
    zones = {
        f"{actor}/pack": _pack_ids(engine, ent),
        f"{actor}/hand": list(engine._hands(ent)),
        f"{actor}/offered": [],
        f"{actor}/journal": list(already),
        f"{actor}/closed": list(closed),
    }
    _seed(engine, actor, extra=extra, feature=fid, zones=zones)
    _play(engine, actor, "recall_mark", document=doc, command_id=spec.get("command_id"))
    _project_catalog(engine, actor, pool)
    written = (engine.campaign.procedure_state or {}).get("zones") or {}
    held_journal = [str(cid) for cid in (
        written.get(f"{actor}/journal") or written.get("journal") or []
    )]
    unlocked = engine._unlock_journal_ids(
        ent, [jid for jid in held_journal if jid not in already])
    book = engine._journal_by_id(ent)
    note = ""
    for eid in unlocked:
        text = str((book.get(eid) or {}).get("text") or "").strip()
        if text:
            note = text
            break
    if not note:
        note = ("I have seen that mark before — in the margins of cases "
                "that never made the papers.")
    recalled.append(fid)
    scene["marks_recalled"] = recalled
    engine.record_fact("character", note, [ent.id])
    payload = {"actor": ent.id, "feature": fid, "note": note,
               "unlocked": unlocked, "cost": cost}
    engine.record_event("recall", payload)
    out = {"kind": "recall", **payload}
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _scale_on_pin(engine, actor: str, raw: int, foe, aim_point) -> tuple[int, bool]:
    """The pin writes glance and mark scaling. The host copies that amount."""
    if raw <= 0 or getattr(foe, "kind", None) != "enemy":
        return raw, False
    glance = aim_point is None and engine._body_shot_glances(foe)
    aimed = aim_point is not None
    bonus = int((aim_point or {}).get("damage_bonus") or 0) if aimed else 0
    mult_pct = 100
    if aimed and (aim_point or {}).get("damage_mult") is not None:
        try:
            mult_pct = int(round(float(aim_point.get("damage_mult")) * 100))
        except (TypeError, ValueError):
            mult_pct = 100
    held = pinned(engine)
    doc = deepcopy(held["document"])
    _ensure_values(doc, [
        {"id": "raw_damage", "label": "Raw damage", "type": "number", "initial": int(raw)},
        {"id": "glance", "label": "Glance", "type": "number", "initial": 1 if glance else 0},
        {"id": "mark_aimed", "label": "Aimed mark", "type": "number", "initial": 1 if aimed else 0},
        {"id": "mark_bonus", "label": "Mark bonus", "type": "number", "initial": bonus},
        {"id": "mark_mult_pct", "label": "Mark multiplier", "type": "number", "initial": mult_pct},
    ])
    _seed(engine, actor, extra={"scaled_damage": 0})
    played = _play(engine, actor, "scale_damage", document=doc)
    outputs = played.get("outputs") if isinstance(played.get("outputs"), dict) else {}
    scaled = int(outputs.get("scaled_damage") if "scaled_damage" in outputs
                 else _read_value(engine, _key(actor, "scaled_damage"), raw))
    return scaled, bool(glance and scaled != raw)


def _write_foe_hp(engine, actor: str, foe, damage: int) -> int:
    """Seed the foe's hit points, let the pin subtract the wound, copy the written HP."""
    player = engine._resolve(actor)
    player_hp = int(player.hp or 0)
    foe_hp = int(foe.hp or 0)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    _ensure_values(doc, [
        {"id": "bonus", "label": "Damage bonus", "type": "number", "initial": max(0, int(damage))},
    ])
    _seed(engine, actor, extra={"hp": foe_hp})
    _play(engine, actor, "deal_damage", document=doc)
    after = _read_value(engine, _key(actor, "hp"), foe_hp)
    values = (engine.campaign.procedure_state or {}).setdefault("values", {})
    values[_key(actor, "hp")] = player_hp
    return after


def _defeat_journal_rows(engine, ent, foe) -> list[str]:
    enc = str(foe.data.get("encounter") or "")
    keys = {
        enc,
        str(engine._enemy_codex_key(foe) or ""),
        str(foe.id or ""),
    }
    rows = []
    for entry in engine._journal_book(ent):
        if not isinstance(entry, dict):
            continue
        unlock = entry.get("unlock") if isinstance(entry.get("unlock"), dict) else {}
        raw_on = unlock.get("on", unlock.get(True))
        if str(raw_on or "").strip() != "defeat":
            continue
        want = str(unlock.get("enemy") or "")
        eid = str(entry.get("id") or "")
        if eid and want and want in keys:
            rows.append(eid)
    return rows


def _unlock_defeat_journal(engine, pc, foe) -> list:
    """The pin moves matching defeat cards. The host copies that zone."""
    already = [str(i) for i in (pc.data.get("journal_unlocked") or [])]
    wanted = [jid for jid in _defeat_journal_rows(engine, pc, foe) if jid not in already]
    if not wanted:
        return []
    held = pinned(engine)
    if held is None:
        return engine._unlock_journal(
            pc, on="defeat",
            enemy=str(foe.data.get("encounter") or "") or engine._enemy_codex_key(foe) or foe.id,
            encounter=str(foe.data.get("encounter") or "") or foe.id)
    doc = deepcopy(held["document"])
    closed = list(wanted)
    cards = [{"id": cid, "label": cid} for cid in sorted(set(closed + already))]
    have = {str(c.get("id")) for c in (doc.get("cards") or []) if isinstance(c, dict)}
    doc["cards"] = list(doc.get("cards") or []) + [row for row in cards if row["id"] not in have]
    for row in doc["procedures"]:
        if row.get("id") == "unlock_defeat":
            steps = [{"op": "commit"}]
            for jid in closed:
                steps.insert(0, {"op": "move", "card": jid, "from": "closed", "to": "journal"})
            row["steps"] = steps
    zones = {
        f"{pc.id}/pack": _pack_ids(engine, pc),
        f"{pc.id}/hand": list(engine._hands(pc)),
        f"{pc.id}/offered": [],
        f"{pc.id}/journal": list(already),
        f"{pc.id}/closed": list(closed),
    }
    _seed(engine, pc.id, zones=zones)
    _play(engine, pc.id, "unlock_defeat", document=doc)
    written = (engine.campaign.procedure_state or {}).get("zones") or {}
    held_journal = [str(cid) for cid in (
        written.get(f"{pc.id}/journal") or written.get("journal") or []
    )]
    return engine._unlock_journal_ids(
        pc, [jid for jid in held_journal if jid not in already])


def _recall_journal_rows(engine, ent) -> list[tuple[str, str]]:
    rows = []
    for entry in engine._journal_book(ent):
        if not isinstance(entry, dict):
            continue
        unlock = entry.get("unlock") if isinstance(entry.get("unlock"), dict) else {}
        raw_on = unlock.get("on", unlock.get(True))
        if str(raw_on or "").strip() != "recall":
            continue
        eid = str(entry.get("id") or "")
        feature = str(unlock.get("feature") or "")
        if eid and feature:
            rows.append((eid, feature))
    return rows


def _card_id(card) -> str:
    if isinstance(card, dict):
        return str(card.get("id") or "")
    return str(card or "")


def _pack_ids(engine, ent) -> list[str]:
    held = []
    for card in ent.inventory or []:
        item_id = _card_id(card)
        if item_id:
            held.append(item_id)
    return held


def _equip(spec: dict, engine) -> dict:
    from .engine import EngineError, ItemNotFoundError, PendingAttackError

    actor = spec.get("actor", "pc")
    item = spec.get("item")
    replace = spec.get("replace")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    if ent.data.get("pending_attack"):
        raise PendingAttackError(actor)
    card = engine._find_item(ent, item)
    if card is None:
        raise ItemNotFoundError(actor, item)
    item_id = str(card.get("id") if isinstance(card, dict) else card)
    wield = card if isinstance(card, dict) else {"id": item_id}
    if not engine._wieldable_card(wield):
        raise EngineError(f"{item!r} is not something you can ready into a hand")
    hands = list(engine._hands(ent))
    if item_id in hands:
        raise EngineError(f"{item!r} is already in hand")
    ready = dict(ent.data.get("hand_ready") or {})
    replaced = None
    locked_slots = sum(int(a.get("slots") or 0) for a in engine._ailments(ent))
    slots = int(engine._rules().get("hand_slots", 2)) - locked_slots
    if len(hands) >= slots:
        if not replace:
            raise EngineError("both hands are full; name the item to swap out")
        old = engine._find_item(ent, replace)
        old_id = str(old.get("id") if isinstance(old, dict) else old) if old else ""
        if old_id not in hands:
            raise EngineError(f"{replace!r} is not in hand")
        replaced = old_id
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    pack = [cid for cid in _pack_ids(engine, ent) if cid not in hands]
    if item_id not in pack:
        pack.append(item_id)
    cards = [{"id": cid, "label": cid} for cid in sorted(set(pack + hands + [item_id]))]
    doc["cards"] = cards
    for row in doc["procedures"]:
        if row.get("id") == "equip":
            steps = []
            if replaced:
                steps.append({"op": "move", "card": replaced, "from": "hand", "to": "pack"})
            steps.append({"op": "move", "card": item_id, "from": "pack", "to": "hand"})
            steps.append({"op": "adjust", "resource": "delay", "amount": {"lit": 1}})
            row["steps"] = steps
    zones = {
        f"{actor}/pack": list(pack),
        f"{actor}/hand": list(hands),
        f"{actor}/offered": [],
        f"{actor}/journal": [str(i) for i in (ent.data.get("journal_unlocked") or [])],
        f"{actor}/closed": [],
    }
    _seed(engine, actor, extra={"delay": 0}, zones=zones)
    _play(engine, actor, "equip", document=doc, command_id=spec.get("command_id"))
    written = (engine.campaign.procedure_state or {}).get("zones") or {}
    held_now = [str(cid) for cid in (written.get(f"{actor}/hand") or written.get("hand") or [])]
    if item_id not in held_now:
        raise EngineError(f"{item!r} did not reach a hand")
    if replaced and replaced in held_now:
        raise EngineError(f"{replace!r} is still in hand")
    if replaced:
        ready.pop(replaced, None)
    hands = held_now
    round_token = int(ent.data.get("round_token", 0) or 0)
    ready[item_id] = round_token + int(engine._rules().get("ready_after_rounds", 1))
    ent.data["hands"] = hands
    ent.data["hand_ready"] = ready
    payload = {"actor": ent.id, "item": item_id, "replaced": replaced,
               "round": round_token, "ready_at": ready[item_id]}
    engine.record_event("equip", payload)
    out = {"kind": "equip", **payload}
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def _react_cost_resource(cost: dict) -> tuple[str, int, str]:
    if not cost:
        return "", 0, ""
    attr, amount = next(iter(cost.items()))
    return str(attr), int(amount), str(attr)


def _react(spec: dict, engine) -> dict:
    from .engine import (
        EngineError, NoPendingAttackError, ReactionError, UnaffordableError,
        attack_hits, affordability_gaps,
    )
    from .rulings import die_kind

    actor = spec.get("actor", "pc")
    reaction_id = str(spec.get("reaction") or "")
    ent = engine._resolve(actor)
    pending = ent.data.get("pending_attack")
    if not pending:
        raise NoPendingAttackError(actor)
    engine._require_reaction(ent, actor, pending)
    reaction = next((r for r in pending.get("reactions") or []
                     if str(r.get("id")) == str(reaction_id)), None)
    if reaction is None:
        raise ReactionError(f"no reaction {reaction_id!r}")
    used = list(pending.get("used") or [])
    if reaction_id in used:
        raise ReactionError(f"reaction {reaction_id!r} already used this attack")
    cost = {str(k): int(v) for k, v in (reaction.get("cost") or {}).items()}
    pool = dict(ent.data.get("pool") or {})
    missing = affordability_gaps(pool, cost)
    if missing:
        raise UnaffordableError(actor, "reaction", reaction_id, missing)
    _require_rust(engine)
    attr, amount, resource = _react_cost_resource(cost)
    authored = reaction.get("check") if isinstance(reaction.get("check"), dict) else {}
    ability = str(authored.get("ability") or "").strip()
    if not ability:
        named = [str(key) for key in cost if str(key).strip()]
        if len(named) == 1:
            ability = named[0]
        elif not named:
            ability = ""
        else:
            raise ReactionError("this reaction has no authored check ability")
    if authored.get("dc") is not None:
        dc = int(authored.get("dc") or 0)
    else:
        dc = int(pending.get("total") or (
            int(pending["d20"]) + int(pending.get("to_hit") or 0)))
    check = dict(authored)
    check["ability"] = ability
    check["dc"] = dc
    excess = 0 if ability else int(reaction.get("defence") or 0)
    built = engine._build_gate(ent, pending.get("attacker"), check, cost, excess=excess)
    prof = int(built.proficiency) + int(built.excess)
    dc = int(built.effective_dc)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    _patch_target(doc, dc)
    _ready_omen_roll(doc, engine, actor, "react")
    _ensure_resources(doc, list(cost))
    for row in doc["procedures"]:
        if row.get("id") == "react":
            if not cost:
                row.pop("cost", None)
            else:
                row["cost"] = _pay_rows(cost)
    extra = {"proficiency": prof}
    for name in cost:
        extra[name] = _pool_attr(pool, name)
    _seed(engine, actor, extra=extra)
    played = _play(engine, actor, "react", document=doc, command_id=spec.get("command_id"))
    _project_catalog(engine, actor, pool)
    used.append(reaction_id)
    pending["used"] = used
    ent.data["reactions_used"] = int(ent.data.get("reactions_used") or 0) + 1
    name = str(reaction.get("name") or reaction_id)
    enemy_face = int(pending["d20"])
    outputs = played.get("outputs") if isinstance(played.get("outputs"), dict) else {}
    natural = int(outputs.get("natural") or played.get("roll") or (_last_faces(engine) or [0])[0])
    if "total" not in outputs:
        raise EngineError("the pin did not write the check total")
    total = int(outputs["total"])
    omen = int(outputs["omen"]) if "omen" in outputs else _read_value(engine, _key(actor, "omen"), 0)
    success = bool(played.get("hit"))
    applied = 0
    if success:
        applied = int(reaction.get("defence", 0) or 0)
        pending["defence"] = int(pending.get("defence", 0)) + applied
        pending["effective_ac"] = int(pending.get("ac", 10)) + pending["defence"]
        pending["would_hit"] = _preview_blow(
            engine, actor, enemy_face + int(pending.get("to_hit") or 0),
            pending["effective_ac"], enemy_face)
    pending["d20"] = enemy_face
    slipped = success and not pending.get("would_hit")
    if success and slipped:
        band = f"{name} holds. You slip the blow."
    elif success:
        band = f"{name} holds. Armour {pending.get('effective_ac')}, and the blow still lands."
    else:
        band = engine._reaction_failed_line(name)
        pending["hit_lands"] = True
        pending["would_hit"] = True
        pending["hit_text"] = band
    ent.data["reaction_last"] = {
        "reaction": reaction_id, "name": name, "success": bool(success),
        "attack": pending.get("id"), "text": band,
    }
    counter = {
        "reaction": reaction_id,
        "name": name,
        "d20": int(natural),
        "dice": [int(natural)],
        "proficiency": prof,
        "excess": int(built.excess),
        "omen": omen,
        "ability": ability or None,
        "total": total,
        "dc": dc,
        "success": success,
        "applied": bool(success),
        "defence": applied,
        "slipped": slipped,
        "die": "player",
        "die_label": str((die_kind(engine._rules(), "player") or {}).get("label") or "Action Die"),
        "cost": cost,
        "note": band,
        "text": band,
        "blow_lands": not success,
    }
    pending["last_counter"] = counter
    ent.data["pending_attack"] = pending
    engine.record_event("reaction", {
        "actor": ent.id, "reaction": reaction_id, "cost": cost,
        "success": success, "d20": int(natural), "total": total, "dc": dc,
        "defence": pending["defence"], "effective_ac": pending["effective_ac"],
        "would_hit": pending["would_hit"],
    })
    engine._results.append({
        "kind": "react", "reaction": reaction_id, "counter": counter,
        "pending_attack": pending,
    })
    engine._save()
    out = {"ok": True, "kind": "react", "reaction": reaction_id,
           "pending_attack": pending, "counter": counter}
    if not success and engine.failed_counter_resolves():
        landed = _resolve({"actor": actor, "type": "resolve"}, engine)
        out["resolved"] = True
        out["pending_attack"] = None
        out["resolution"] = landed
        out["auto_resolved"] = True
    return out


def _damage_draw(formula) -> tuple[int, int, int]:
    if formula is None:
        return 0, 0, 0
    if isinstance(formula, (int, float)):
        return 0, 0, int(formula)
    text = str(formula).strip()
    if text.isdigit():
        return 0, 0, int(text)
    match = _DAMAGE.match(text)
    if not match:
        return 1, 4, 0
    count = int(match.group(1) or 1)
    sides = int(match.group(2))
    bonus = int(match.group(3) or 0)
    return count, sides, bonus


def _land_steps(count: int, sides: int, bonus: int) -> list:
    damage = (
        [
            {"op": "roll", "as": "damage", "count": {"lit": max(1, count)},
             "sides": max(2, sides), "mode": "sum"},
            {"op": "set", "name": "hurt", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "damage", "reading": "sum"},
                    {"ref": "value.bonus"},
                ],
            }},
        ]
        if count > 0 else
        [{"op": "set", "name": "hurt", "type": "number", "value": {"lit": max(0, bonus)}}]
    )
    damage.append({"op": "branch", "when": {"ref": "critical"}, "then": [
        {"op": "set", "name": "hurt", "type": "number", "value": {
            "calc": "mul", "of": [{"ref": "hurt"}, {"ref": "value.crit_multiplier"}],
        }},
    ]})
    return [
        {"op": "set", "name": "fumble", "type": "boolean", "value": {
            "calc": "eq", "of": [{"ref": "value.natural"}, {"ref": "value.fumble_natural"}],
        }},
        {"op": "set", "name": "critical", "type": "boolean", "value": {
            "calc": "eq", "of": [{"ref": "value.natural"}, {"ref": "value.crit_natural"}],
        }},
        {"op": "compare", "as": "margin", "left": {"ref": "value.total"},
         "right": {"ref": "value.target"}},
        {"op": "set", "name": "cleared", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
        {"op": "set", "name": "success", "type": "boolean", "value": {
            "any": [{"ref": "critical"}, {"ref": "cleared"}],
        }},
        {"op": "branch", "when": {"ref": "fumble"}, "then": [
            {"op": "set", "name": "success", "type": "boolean", "value": {"lit": False}},
        ]},
        {"op": "branch", "when": {"ref": "success"}, "then": damage, "else": [
            {"op": "set", "name": "hurt", "type": "number", "value": {"lit": 0}},
        ]},
        {"op": "adjust", "resource": "hp", "amount": {
            "calc": "sub", "of": [{"lit": 0}, {"ref": "hurt"}],
        }},
        {"op": "commit"},
    ]


def _resolve(spec: dict, engine) -> dict:
    from .engine import NoPendingAttackError

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    pending = ent.data.get("pending_attack")
    if not pending:
        raise NoPendingAttackError(actor)
    _require_rust(engine)
    natural = int(pending["d20"])
    to_hit = int(pending["to_hit"])
    ac = int(pending.get("effective_ac", pending.get("ac", 10)))
    total = natural + to_hit
    held = pinned(engine)
    doc = deepcopy(held["document"])
    count, sides, bonus = _damage_draw(pending.get("damage"))
    _ensure_values(doc, [
        {"id": "total", "label": "Blow", "type": "number",
         "initial": total if not pending.get("hit_lands") else max(total, ac)},
        {"id": "bonus", "label": "Damage bonus", "type": "number", "initial": bonus},
        {"id": "natural", "label": "Natural", "type": "number", "initial": natural},
    ])
    _patch_target(doc, ac)
    for row in doc["procedures"]:
        if row.get("id") == "land_blow":
            row["steps"] = _land_steps(count, sides, bonus)
    if pending.get("hit_lands"):
        # A failed counter already decided the blow lands.
        for row in doc["procedures"]:
            if row.get("id") == "land_blow":
                row["steps"][5]["when"] = {"lit": False, "type": "boolean"}
                row["steps"][6]["when"] = {"lit": True, "type": "boolean"}
                row["steps"][6].pop("else", None)
    _seed(engine, actor)
    played = _play(engine, actor, "land_blow", document=doc, command_id=spec.get("command_id"))
    outputs = played.get("outputs") if isinstance(played.get("outputs"), dict) else {}
    hit = bool(pending.get("hit_lands")) or bool(played.get("hit"))
    damage = 0
    damage_dice: list = []
    if hit:
        faces = _last_faces(engine)
        if count > 0:
            damage_dice = faces[-count:] if faces else []
            if damage_dice and engine.campaign.roll_log:
                # The blow is the foe's die. Catalog records that actor on the damage roll.
                engine.campaign.roll_log[-1].actor = str(pending.get("attacker") or actor)
        damage = int(outputs.get("hurt") or 0)
        after = _read_value(engine, _key(actor, "hp"), int(ent.hp or 0))
        if after != int(ent.hp or 0):
            source = pending.get("attack_name") or f"{pending['attacker_name']}'s attack"
            _commit_hp(engine, ent.id, after, str(source))
        extra = pending.get("attack_extra") or {}
        if isinstance(extra, dict) and extra.get("sanity"):
            engine._apply_sanity(ent, int(extra["sanity"]),
                                 str(pending.get("attack_name") or "boss attack"))
    result = {**pending, "hit": hit, "damage": damage,
              "damage_dice": damage_dice, "resolved": True}
    ent.data.pop("pending_attack", None)
    engine.record_event("enemy_attack", {"actor": ent.id, **result})
    engine._results.append({"kind": "enemy_attack", **result})
    nxt = None
    queue = [str(x) for x in (ent.data.get("pending_attack_queue") or []) if x]
    while queue:
        foe_id = queue.pop(0)
        ent.data["pending_attack_queue"] = list(queue)
        foe = engine.campaign.entity(foe_id)
        if foe is None or foe.kind != "enemy" or not foe.alive():
            continue
        if not engine._shares_place(ent, foe):
            continue
        face, drawn = _stage_face(engine, actor, foe)
        nxt = _pending_from_face(engine, ent, foe, face, drawn)
        break
    if nxt:
        result["next_pending"] = nxt
    else:
        ent.data.pop("pending_attack_queue", None)
    engine._save()
    out = {"ok": True, "kind": "enemy_attack", **result}
    return out


def _commit_spend(ab: dict, spend) -> dict:
    from .engine import UnaffordableError

    cost = _cost_map(ab.get("cost"))
    commit = dict(cost)
    if spend:
        declared = {str(k): int(v) for k, v in spend.items()}
        short = [k for k, need in cost.items() if int(declared.get(k, need)) < int(need)]
        extra_keys = [k for k in declared if k not in cost]
        if short or extra_keys:
            raise UnaffordableError("", "", "", short or extra_keys)
        commit = {k: int(declared.get(k, need)) for k, need in cost.items()}
    return commit


def _play_card_on_pin(engine, ent, actor: str, card, item_label: str, ability,
                      target, purpose, spend, *, kind: str, command_id=None) -> dict:
    from .engine import (
        AbilityNotFoundError, EngineError, UnaffordableError, affordability_gaps,
        find_ability,
    )

    ab = find_ability(card, ability)
    if ab is None:
        engine._results.append({"kind": kind, "actor": actor, "item": item_label,
                                "rejected": True, "reason": "no such ability"})
        raise AbilityNotFoundError(actor, item_label, ability)
    try:
        commit = _commit_spend(ab, spend)
    except UnaffordableError as exc:
        engine._results.append({"kind": kind, "actor": actor, "item": item_label,
                                "rejected": True, "reason": "below requirement",
                                "missing": list(exc.missing) if hasattr(exc, "missing") else []})
        raise
    pool = dict(ent.data.get("pool") or {})
    missing = affordability_gaps(pool, commit)
    if missing:
        engine._results.append({"kind": kind, "actor": actor, "item": item_label,
                                "rejected": True, "reason": "unaffordable", "missing": missing})
        raise UnaffordableError(actor, item_label, ability, missing)
    wants_target = any("damage" in (ab.get(k) or {}) for k in
                       ("effect", "partial_effect", "fail_effect"))
    if wants_target and not target:
        target = engine._sole_foe_ref(ent)
    aim_point = None
    if target and wants_target:
        foe, aim_point = engine._resolve_combat_aim(ent, target)
        target = foe.id
    check = ab.get("check") if isinstance(ab.get("check"), dict) else None
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    _ensure_resources(doc, list(commit))
    extra = {}
    for name in commit:
        extra[name] = _pool_attr(pool, name)
    procedure = "play_card_plain"
    result = "done"
    breakdown = None
    natural = 0
    force = 0
    if check:
        check_attr = str(check.get("ability") or "")
        force = int(commit.get(check_attr, 0)) if check_attr else 0
        excess_pts = max(0, force - int(_cost_map(ab.get("cost")).get(check_attr, 0)))
        from .gate import EXCESS_CAP
        bonus = min(EXCESS_CAP, excess_pts)
        gate = engine._build_gate(ent, target, check, _cost_map(ab.get("cost")),
                                  excess=bonus, weak_point=aim_point)
        prof = int(gate.proficiency) + int(gate.excess)
        dc = int(gate.effective_dc)
        partial = check.get("partial", 0)
        partial = 3 if partial is True else (0 if partial is None else int(partial or 0))
        floor = dc - partial if partial else dc + 1
        _patch_target(doc, dc)
        _ready_omen_roll(doc, engine, actor, "play_card")
        _ensure_values(doc, [
            {"id": "partial_floor", "label": "Partial floor", "type": "number", "initial": floor},
        ])
        extra["proficiency"] = prof
        procedure = "play_card"
        for row in doc["procedures"]:
            if row.get("id") == procedure:
                if commit:
                    row["cost"] = _pay_rows(commit)
                else:
                    row.pop("cost", None)
    else:
        for row in doc["procedures"]:
            if row.get("id") == procedure:
                if commit:
                    row["cost"] = _pay_rows(commit)
                else:
                    row.pop("cost", None)
    _seed(engine, actor, extra=extra)
    played = _play(engine, actor, procedure, document=doc, command_id=command_id)
    _project_catalog(engine, actor, pool)
    if check:
        outputs = played.get("outputs") if isinstance(played.get("outputs"), dict) else {}
        natural = int(outputs.get("natural") or played.get("roll") or (_last_faces(engine) or [0])[0])
        total = int(outputs.get("total") or (natural + int(extra.get("proficiency") or 0)))
        success = bool(played.get("hit"))
        if success and (bool(outputs.get("critical")) or total >= 20):
            result = "crit"
        elif success:
            result = "success"
        elif bool(outputs.get("partial")):
            result = "partial"
        else:
            result = "fail"
        effect = engine._effect_for(ab, result)
        if result == "crit" and "damage" in effect and force:
            from .dice import DiceError, parse_formula

            raw = effect["damage"]
            if isinstance(raw, (int, float)):
                effect["damage"] = int(raw) + force
            else:
                text = str(raw).strip()
                if text.lstrip("-").isdigit():
                    effect["damage"] = int(text) + force
                else:
                    try:
                        spec = parse_formula(text)
                    except DiceError:
                        pass
                    else:
                        keep = (f"kh{spec['kh']}" if spec["kh"] else
                                f"kl{spec['kl']}" if spec["kl"] else "")
                        effect["damage"] = (
                            f"{spec['count']}d{spec['sides']}{spec['mod'] + force:+d}{keep}"
                        )
        breakdown = gate.breakdown(natural)
        breakdown["force"] = force
        if aim_point is not None:
            breakdown["weak_point"] = str(aim_point.get("id") or aim_point.get("name") or "")
    else:
        effect = dict(ab.get("effect") or {})
    applied = _apply_card_effect(engine, ent, actor, target, effect, aim_point)
    if target and ent.kind == "pc":
        try:
            tgt_ent = engine._resolve(target)
        except EngineError:
            tgt_ent = None
        if tgt_ent is not None and tgt_ent.kind == "enemy" and tgt_ent.alive():
            engine._ensure_fight(ent)
    target_name = ""
    if target:
        try:
            target_name = engine._resolve(target).name
        except Exception:
            target_name = str(target)
    if aim_point is not None:
        mark = str(aim_point.get("name") or aim_point.get("id") or "").strip()
        if mark:
            target_name = f"{target_name}'s {mark}" if target_name else mark
    payload = {"actor": ent.id, "item": item_label, "ability": ability, "cost": commit,
               "result": result, "effect": effect, "target": target,
               "target_name": target_name}
    if aim_point is not None:
        payload["weak_point"] = str(aim_point.get("id") or aim_point.get("name") or "")
    if breakdown is not None:
        payload["gate"] = breakdown
    engine.record_event("ability_used", payload)
    out = {"kind": kind, "actor": actor, "item": item_label, "ability": ability,
           "cost": commit, "result": result, "target": target,
           "target_name": target_name, "effect": effect,
           **({"gate": breakdown} if breakdown else {}),
           **({"weak_point": payload.get("weak_point")} if aim_point else {}),
           **applied}
    engine._results.append(out)
    item_ent = engine.campaign.entities.get(str(card.get("id") if isinstance(card, dict) else card))
    if item_ent is None:
        item_ent = engine._world_item(str(card.get("id") if isinstance(card, dict) else "") or item_label)
    if item_ent is not None:
        engine.emit_clock_event(
            "item_use", actor=ent, item=item_ent.id,
            ability=str(ability or ""), owner=item_ent.id,
        )
    engine._save()
    return out


def _apply_card_effect(engine, ent, actor: str, target, effect: dict, aim_point) -> dict:
    held = dict(effect or {})
    damage = held.pop("damage", None)
    applied = engine._apply_effect(ent, target, held, weak_point=aim_point)
    if damage is None or not target:
        return applied
    try:
        tgt = engine._resolve(target)
    except Exception:
        return applied
    count, sides, bonus = _damage_draw(damage)
    raw = int(bonus)
    actor_hp = int(ent.hp or 0)
    if count > 0:
        doc = deepcopy((pinned(engine) or {}).get("document") or {})
        _ensure_values(doc, [
            {"id": "bonus", "label": "Damage bonus", "type": "number", "initial": bonus},
        ])
        for row in doc["procedures"]:
            if row.get("id") == "deal_damage":
                row["steps"] = [
                    {"op": "roll", "as": "damage", "count": {"lit": max(1, count)},
                     "sides": max(2, sides), "mode": "sum"},
                    {"op": "set", "name": "hurt", "type": "number", "value": {
                        "calc": "add", "of": [
                            {"read": "damage", "reading": "sum"},
                            {"ref": "value.bonus"},
                        ],
                    }},
                    {"op": "commit"},
                ]
                row["outputs"] = [{"name": "hurt", "type": "number"}]
        _seed(engine, actor, extra={"hp": actor_hp})
        played = _play(engine, actor, "deal_damage", document=doc)
        outputs = played.get("outputs") if isinstance(played.get("outputs"), dict) else {}
        raw = int(outputs.get("hurt") or 0)
        faces = _last_faces(engine)
        if faces:
            applied["damage_dice"] = faces[-count:]
    scaled = raw
    if tgt.kind == "enemy":
        scaled, glancing = _scale_on_pin(engine, actor, raw, tgt, aim_point)
        if glancing:
            applied["glancing"] = True
    doc = deepcopy((pinned(engine) or {}).get("document") or {})
    _ensure_values(doc, [
        {"id": "bonus", "label": "Damage bonus", "type": "number", "initial": max(0, scaled)},
    ])
    _seed(engine, actor, extra={"hp": int(tgt.hp or 0)})
    _play(engine, actor, "deal_damage", document=doc)
    after = _read_value(engine, _key(actor, "hp"), int(tgt.hp or 0))
    values = (engine.campaign.procedure_state or {}).setdefault("values", {})
    values[_key(actor, "hp")] = actor_hp
    old = int(tgt.hp or 0)
    if after != old:
        _commit_hp(engine, tgt.id, after, f"{ent.name}'s damage")
    applied["damage"] = old - int(tgt.hp or 0)
    applied["new_hp"] = int(tgt.hp or 0)
    if tgt.kind == "enemy" and aim_point is not None and applied.get("damage", 0) > 0:
        mark_hit = engine._apply_mark_on_hit(ent, tgt, aim_point)
        if mark_hit:
            applied["mark_effect"] = mark_hit
    return applied


def _use_ability(spec: dict, engine) -> dict:
    from .engine import (
        EngineError, HandNotReadyError, ItemNotFoundError, NotInHandError,
        PendingAttackError,
    )

    actor = spec.get("actor", "pc")
    item = spec.get("item")
    ability = spec.get("ability")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    if ent.data.get("pending_attack"):
        raise PendingAttackError(actor)
    card = engine._find_item(ent, item)
    if card is None:
        engine._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                "rejected": True, "reason": "not in hand"})
        raise ItemNotFoundError(actor, item)
    item_id = str(card.get("id") if isinstance(card, dict) else card)
    if engine.campaign.ruleset == "dicebound" and engine.in_combat(actor):
        if item_id not in engine._hands(ent):
            engine._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                    "rejected": True, "reason": "not in hand"})
            raise NotInHandError(actor, item)
        if not engine._hand_ready(ent, item_id):
            engine._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                    "rejected": True, "reason": "not yet active"})
            raise HandNotReadyError(actor, item)
    locked = {a.get("item") for a in engine._ailments(ent) if a.get("item")}
    if item_id in locked:
        engine._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                "rejected": True, "reason": "that hand will not answer"})
        raise EngineError("that hand will not answer")
    world_card = engine.campaign.entities.get(item_id) or engine._world_item(item_id)
    if world_card is not None and world_card.data.get("broken"):
        raise EngineError(f"{world_card.name} is broken")
    played = _play_card_on_pin(
        engine, ent, actor, card, item, ability, spec.get("target"),
        spec.get("purpose"), spec.get("spend"), kind="use_ability",
        command_id=spec.get("command_id"),
    )
    return {"ok": True, **played}


def _improvise(spec: dict, engine) -> dict:
    from .engine import EngineError, NotHereError, PendingAttackError

    actor = spec.get("actor", "pc")
    item = spec.get("item")
    ent = engine._resolve(actor)
    engine._require_alive(ent)
    if ent.data.get("pending_attack"):
        raise PendingAttackError(actor)
    world = engine._world_item(item)
    here = engine.campaign.current_location
    if world is None or world.data.get("at") != here:
        raise NotHereError(item)
    if not world.data.get("improvised"):
        raise EngineError(f"{world.name!r} is not something you can snatch up and use")
    revealed = {str(i) for i in (engine._scene(ent).get("revealed") or [])}
    if world.id not in revealed:
        raise NotHereError(item)
    abilities = [a for a in (world.data.get("abilities") or []) if isinstance(a, dict)]
    if not abilities:
        raise EngineError(f"{world.name!r} has no use here")
    card = {"id": world.id, "name": world.name, "abilities": abilities}
    use = spec.get("ability") or abilities[0].get("name") or abilities[0].get("id")
    out = _play_card_on_pin(
        engine, ent, actor, card, world.id, use, spec.get("target"),
        spec.get("purpose"), spec.get("spend"), kind="improvise",
        command_id=spec.get("command_id"),
    )
    uses = int(world.data.get("uses", engine._rules().get("improvised_uses") or 1) or 1) - 1
    world.data["uses"] = max(0, uses)
    broken = uses <= 0
    if broken:
        world.data["at"] = None
        world.data["broken"] = True
    engine.record_event("improvised", {"actor": ent.id, "item": world.id,
                                       "ability": use, "uses_left": max(0, uses)})
    out["improvised"] = True
    out["broken"] = broken
    engine._results[-1] = out
    engine._save()
    return {"ok": True, **out}


def bargain_from_rules(rules: dict | None) -> dict:
    rules = rules if isinstance(rules, dict) else {}
    nested = rules.get("bargain") if isinstance(rules.get("bargain"), dict) else {}
    facts = rules.get("bargain_facts")
    if not isinstance(facts, list):
        facts = nested.get("facts") if isinstance(nested.get("facts"), list) else []
    held = {
        "npc": str(rules.get("bargain_npc") or nested.get("npc") or "").strip(),
        "item": str(rules.get("bargain_item") or nested.get("item") or "").strip(),
        "die": str(rules.get("bargain_die") or nested.get("die") or "").strip(),
        "seed": int(rules.get("bargain_seed") if rules.get("bargain_seed") is not None
                    else nested.get("seed") or 0),
        "facts": [str(item) for item in facts if str(item).strip()],
        "objective": str(rules.get("bargain_objective") or nested.get("objective") or "").strip(),
        "text": str(rules.get("bargain_text") or nested.get("text") or "").strip(),
    }
    if not held["npc"] or not held["item"]:
        return {}
    return held


def _bargain_rules(engine) -> dict:
    from .engine import EngineError

    pin = pinned(engine) or {}
    held = pin.get("bargain") if isinstance(pin.get("bargain"), dict) else None
    if not isinstance(held, dict) or not held:
        held = bargain_from_rules(engine._rules())
    if not isinstance(held, dict) or not held.get("npc") or not held.get("item"):
        raise EngineError("this book has no authored bargain")
    return held


def _quilp_bargain(spec: dict, engine) -> dict:
    from .dice import MAX_DICE, dice_shape
    from .engine import EngineError

    actor = spec.get("actor", "pc")
    ent = engine._resolve(actor)
    bargain = _bargain_rules(engine)
    npc_id = str(bargain.get("npc") or "")
    item_id = str(bargain.get("item") or "")
    quilp = engine._present_npc(npc_id)
    if quilp is None:
        raise EngineError("the bargain keeper is not here")
    count, _sides, _cap, _budget = dice_shape(engine._rules())
    ceiling = max(MAX_DICE, count + 1)
    if int(ent.data.get("dice_unlocked", count) or count) >= ceiling:
        raise EngineError("the bargain is already kept")
    scrap = engine._find_item(ent, item_id)
    if scrap is None:
        raise EngineError("you have nothing to offer for that bargain")
    _require_rust(engine)
    held = pinned(engine)
    doc = deepcopy(held["document"])
    pack = _pack_ids(engine, ent)
    if item_id not in pack:
        pack.append(item_id)
    doc["cards"] = [{"id": cid, "label": cid} for cid in sorted(set(pack + [item_id]))]
    seed = max(0, int(bargain.get("seed") or 0))
    for row in doc["procedures"]:
        if row.get("id") == "keep_bargain":
            row["steps"][0]["card"] = item_id
            row["steps"][1]["amount"] = {"lit": seed}
            row["steps"][2]["amount"] = {"lit": max(1, ceiling - int(ent.data.get("dice_unlocked") or count))}
    zones = {
        f"{actor}/pack": list(pack),
        f"{actor}/hand": list(engine._hands(ent)),
        f"{actor}/offered": [],
    }
    _seed(engine, actor, extra={
        "face_points": int(ent.data.get("face_points") or 0),
        "dice_unlocked": int(ent.data.get("dice_unlocked") or count),
    }, zones=zones)
    _play(engine, actor, "keep_bargain", document=doc, command_id=spec.get("command_id"))
    written = (engine.campaign.procedure_state or {}).get("zones") or {}
    offered = [str(cid) for cid in (written.get(f"{actor}/offered") or written.get("offered") or [])]
    if item_id not in offered:
        raise EngineError("the bargain did not take the offered scrap")
    ent.data["inventory"] = [
        card for card in (ent.data.get("inventory") or [])
        if _card_id(card) != item_id
    ]
    world = engine._world_item(item_id)
    if world is not None:
        world.data["at"] = None
        world.data["held_by"] = quilp.id
    learned = []
    for fact_id in bargain.get("facts") or []:
        if engine._impart_fact_id(ent, str(fact_id)):
            learned.append(str(fact_id))
    if learned:
        engine._on_facts_learned(ent, learned)
    objective = str(bargain.get("objective") or "")
    if objective and objective in engine.campaign.objectives:
        engine.set_objective(objective, "complete")
    die_id = str(bargain.get("die") or "")
    _project_catalog(engine, actor)
    if die_id and not any(str((row or {}).get("id") or "") == die_id
                          for row in (ent.data.get("dice") or [])):
        raise EngineError("the bargain did not settle the authored die")
    engine._sync_proficiency(ent)
    text = str(bargain.get("text") or "").strip() or (
        "The bargain is kept. Another die settles into your palm.")
    engine.record_fact("character", text, [ent.id])
    out = {
        "kind": "quilp_bargain",
        "actor": ent.id,
        "text": text,
        "who": quilp.name,
        "granted_die": die_id,
        "face_points": ent.data["face_points"],
        "dice_unlocked": ent.data["dice_unlocked"],
    }
    engine.record_event("quilp_bargain", out)
    engine._results.append(out)
    engine._save()
    return {"ok": True, **out}


def begin_pending(engine, actor_ent, target_ref: str):
    """Stage one enemy blow on the pin. Unpinned saves stay on the catalog."""
    if actor_ent.data.get("pending_attack"):
        return None
    foe = engine.campaign.entity(target_ref)
    if foe is None or foe.kind != "enemy" or not foe.alive():
        return None
    if not actor_ent.alive():
        return None
    if not engine._shares_place(actor_ent, foe):
        return None
    _require_rust(engine)
    face, drawn = _stage_face(engine, actor_ent.id, foe)
    pending = _pending_from_face(engine, actor_ent, foe, face, drawn)
    engine._save()
    return pending
