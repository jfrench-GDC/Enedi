"""Requirement 24: each decision that moved to Rust, before and after the move.

``before`` asks the Python catalogue function the family shipped with. ``after``
plays the same faces on a new campaign through the seated command, with Python
gameplay off. Every decision in ``core/wave3`` has a row here, or a named reason
why Python never decided it. The check programs, Dicebound, Lantern and Frame
have their own before-and-after tests beside their routes.
"""

import importlib
import inspect
import json
import pkgutil
import tempfile
import unittest
from contextlib import nullcontext
from pathlib import Path
from unittest.mock import patch

from dmcore import core_bridge, engines, rules, systems
from dmcore import engine as engine_module
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError
from dmcore.engines import d20sys, fifth, fourth, gurps, icrpg, ore, osr, tiny
from dmcore.playtest_stats import replay_playthrough
from dmcore.procedure_play import TableRunner, ensure_executor, panel
from dmcore.procedures import ProcedureError
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import Entity, StateStore
from dmcore.wave3_play import FAMILIES

from tests._util import FakeRoller

SHIPPED = systems.OVERLAY_DIR
ROOT = Path(__file__).resolve().parents[2]
D20 = (1, 2, 9, 10, 11, 12, 15, 19, 20)
THREE = ((1, 1, 1), (1, 1, 2), (1, 2, 2), (2, 2, 2), (3, 3, 3), (3, 4, 4), (4, 4, 4),
         (5, 5, 5), (6, 6, 5), (6, 6, 6))
MARA = {"abilities": {"STR": 4, "DEX": 2, "CON": 1, "WIS": -1},
        "skills": {"Guns": 11, "Open Locks": 35}, "stats": {"DEX": 3, "Dodge": 9}}
EXPERT = {"abilities": {"STR": -1, "DEX": -2, "CON": 3, "WIS": 7},
          "skills": {"Guns": 16, "Open Locks": 80}, "stats": {"DEX": 0, "Dodge": 15}}
SHEETS = (MARA, EXPERT)


def mod(sheet, key):
    return sheet["abilities"][key]


def graded(outcome, **more):
    return {"success": outcome.success, "total": outcome.total, **more}


def d20_attack(sheet, faces, _state):
    out = d20sys.attack(faces[0], mod(sheet, "STR"), 15)
    return graded(out, _threat=int(out.detail["threat"]))


def fifth_attack(sheet, faces, _state):
    out = fifth.attack(faces[0], mod(sheet, "STR"), 15)
    return graded(out, _critical=int(out.detail["critical"]))


def d20_damage(sheet, faces, _state):
    return {"total": max(0, d20sys.damage(faces[0], mod(sheet, "STR")).total)}


def fifth_damage(sheet, faces, state):
    out = fifth.damage(faces[0], modifier=mod(sheet, "STR"), critical=state["critical"] == 1)
    return {"total": max(0, out.total), "_critical": 0}


def death_save(_sheet, faces, _state):
    out = fifth.death_save(faces[0])
    return graded(out, failures=out.detail["failures"], successes=out.detail["successes"])


def hit_points(_sheet, _faces, state):
    out = d20sys.hit_points(state["hp"])
    band = {"dead": 0, "dying": 1, "disabled": 2, "up": 3}[out.level]
    return {"success": out.success, "_band": band}


def surge(_sheet, _faces, state):
    out = fourth.spend_surge(state["hp"], 10, state["surges"])
    return {"hp": out.detail["hp"], "_surges": out.detail["surges"]}


def challenge(_sheet, _faces, state):
    out = fourth.skill_challenge(state["successes"] + 1, 0, need=2)
    return {"success": out.level == "complete", "_successes": out.total}


def degrees(sheet, faces, _state):
    out = fourth.attack(faces[0], mod(sheet, "WIS"), 15, degrees=True)
    rank = {"critical-fail": -1, "fail": 0, "success": 1, "critical": 2}[out.level]
    return graded(out, _degree=rank)


def steel(sheet, faces, _state):
    out = fourth.draw_steel(sum(faces) + mod(sheet, "WIS"))
    return graded(out, _tier={"low": 0, "mid": 1, "high": 2}[out.level])


def trespasser(sheet, faces, _state):
    total = faces[0] + mod(sheet, "WIS")
    out = fourth.trespasser(total - 15)
    return {"success": out.success, "total": total,
            "_sparks": out.detail["sparks"], "_shadows": out.detail["shadows"]}


def torch(_sheet, _faces, state):
    out = osr.torch_clock(24 - state["torch"] + 1, 24)
    return {"torch": out.detail["remaining"]}


def reaction(_sheet, faces, _state):
    out = osr.reaction(sum(faces))
    band = [name for _lo, _hi, name in osr.REACTION].index(out.level)
    return graded(out, _reaction=band)


def effort(_sheet, faces, state):
    lit = state["ultimate"] == 1
    out = icrpg.effort(faces[0], ultimate=lit, ultimate_die=faces[1] if lit else 0)
    return {"total": out.total, "_effort": out.total, "_ultimate": 0}


def attempt(**difficulty):
    def before(sheet, faces, _state):
        out = icrpg.attempt(faces[0], sheet["stats"]["DEX"], 12, **difficulty)
        return graded(out, _ultimate=int(out.detail["ultimate"]))
    return before


def wear(_sheet, _faces, state):
    return {"dealt": state["effort"],
            "other_hp": icrpg.wear(state["other_hp"], state["effort"]).total}


def tick(_sheet, _faces, state):
    out = icrpg.tick(state["timer"])
    # The old reading called a timer that goes off a failure. The move names it done.
    return {"success": out.detail["happens"], "timer": out.detail["remaining"]}


GRADE = {"critical-fail": -1, "fail": 0, "success": 1, "critical": 2}


def under(source, key, rule):
    def before(sheet, faces, _state):
        out = rule(list(faces), sheet[source][key])
        return graded(out, _grade=GRADE[out.level])
    return before


def contest(sheet, faces, _state):
    out = gurps.contest(list(faces[:3]), sheet["skills"]["Guns"], list(faces[3:]), 11)
    return graded(out)


def injury(_sheet, _faces, _state):
    out = gurps.damage_after_dr(6, 2)
    return {"success": out.success, "dealt": out.total}


def spend_fp(_sheet, _faces, state):
    return {"fp": gurps.spend_fp(state["fp"], 1)["fp"]}


def strike(_sheet, faces, _state):
    out = ore.strike(list(faces), difficulty=5)
    return {"success": out.success, "width": out.detail["width"],
            "height": out.detail["height"], "dealt": out.total}


def wound(apply):
    def before(_sheet, _faces, state):
        body = {"torso": {"boxes": 2, "shock": state["shock"], "killing": state["killing"]}}
        after = apply(body, "torso")["torso"]
        return {"shock": after["shock"], "killing": after["killing"]}
    return before


BOXES = [{"shock": s, "killing": k} for s in range(3) for k in range(3 - s)]
one = [(face,) for face in D20]
d8 = [(face,) for face in range(1, 9)]
pair = [(1, 1), (1, 2), (2, 3), (4, 4), (1, 6), (6, 1), (4, 5), (5, 5), (6, 6)]

# Family, decision, the old rule, the faces, and any balances set first.
ROWS = [
    ("d20", "save", lambda s, f, _: graded(d20sys.save(f[0], mod(s, "WIS"), 15)), one, [{}]),
    ("d20", "take20", lambda s, f, _: {"success": d20sys.take20(mod(s, "WIS"), 15).success}, [()], [{}]),
    ("d20", "initiative", lambda s, f, _: {"order": d20sys.initiative(f[0], mod(s, "DEX")).total}, one, [{}]),
    ("d20", "attack", d20_attack, one, [{}]),
    ("d20", "confirm", lambda s, f, _: graded(d20sys.confirm(f[0], mod(s, "STR"), 15), _threat=0),
     one, [{"threat": 1}]),
    ("d20", "damage", d20_damage, d8, [{}]),
    ("d20", "opportunity", lambda s, f, _: {"success": d20sys.opportunity(leaving_threatened=True).success},
     [()], [{}]),
    ("d20", "hit_points", hit_points, [()], [{"hp": n} for n in (-10, -9, -1, 0, 1, 10)]),
    ("fifth", "attack", fifth_attack, one, [{}]),
    ("fifth", "damage", fifth_damage, d8, [{"critical": 0}, {"critical": 1}]),
    ("fifth", "death_save", death_save, one, [{}]),
    ("fifth", "concentration",
     lambda s, f, _: graded(fifth.concentration(f[0], mod(s, "CON"), 12), dc=10), one, [{}]),
    ("fourth", "attack", lambda s, f, _: graded(fourth.attack(f[0], mod(s, "WIS"), 15)), one, [{}]),
    ("fourth", "spend_surge", surge, [()], [{"hp": n, "surges": 2} for n in (0, 4, 8, 9, 10)]),
    ("fourth", "bloodied", lambda s, f, st: {"success": fourth.bloodied(st["hp"], 10)},
     [()], [{"hp": n} for n in (0, 5, 6, 10)]),
    ("fourth", "skill_challenge", challenge, [()], [{"successes": n} for n in (0, 1, 2)]),
    ("fourth", "degrees", degrees, one, [{}]),
    ("fourth", "draw_steel", steel, [(1, 1), (5, 6), (6, 7), (8, 9), (10, 10)], [{}]),
    ("fourth", "trespasser", trespasser, one, [{}]),
    ("osr", "attack", lambda s, f, _: graded(osr.attack(f[0], mod(s, "STR"), 15)), one, [{}]),
    ("osr", "torch", torch, [()], [{"torch": n} for n in (24, 2, 1)]),
    ("osr", "wandering", lambda s, f, _: graded(osr.wandering(f[0])), d8[:6], [{}]),
    ("osr", "thief", lambda s, f, _: graded(osr.thief(f[0], s["skills"]["Open Locks"])),
     [(1,), (35,), (36,), (80,), (81,), (100,)], [{}]),
    ("osr", "morale", lambda s, f, _: graded(osr.morale(sum(f), 7)), pair, [{}]),
    ("osr", "chance", lambda s, f, _: graded(osr.chance(f[0])), d8[:6], [{}]),
    ("osr", "reaction", reaction, pair, [{}]),
    ("osr", "initiative", lambda s, f, _: graded(osr.initiative(*f), _order=f[0]), pair, [{}]),
    ("tiny", "advantage", lambda s, f, _: {"success": tiny.advantage(list(f)).success},
     [(1, 2, 4), (4, 4, 5), (6, 1, 1)], [{}]),
    ("tiny", "disadvantage", lambda s, f, _: {"success": tiny.disadvantage(list(f)).success}, d8[:6], [{}]),
    ("tiny", "evade", lambda s, f, _: {"success": tiny.evade(list(f)).success}, pair, [{}]),
    ("icrpg", "hard", attempt(hard=True), one, [{}]),
    ("icrpg", "easy", attempt(easy=True), one, [{}]),
    *[("icrpg", f"effort_d{n}", effort, [(1, 7), (n, 12)],
       [{"ultimate": 0}, {"ultimate": 1}]) for n in icrpg.EFFORT_SIDES],
    ("icrpg", "wear", wear, [()], [{"effort": e, "other_hp": h} for e, h in ((1, 10), (9, 10), (12, 10))]),
    ("icrpg", "dying", lambda s, f, _: {"rounds": icrpg.dying(f[0]).detail["rounds"]}, d8[:6], [{"hp": 0}]),
    ("icrpg", "timer", lambda s, f, _: {"timer": icrpg.timer(f[0]).detail["remaining"]}, d8[:4], [{}]),
    ("icrpg", "tick", tick, [()], [{"timer": n} for n in (3, 2, 1)]),
    ("gurps", "defense", under("stats", "Dodge", gurps.defense), THREE, [{}]),
    ("gurps", "success", under("skills", "Guns", gurps.success_roll), THREE, [{}]),
    ("gurps", "contest", contest, [a + b for a in THREE for b in THREE[4:7]], [{}]),
    ("gurps", "injury", injury, [()], [{}]),
    ("gurps", "spend_fp", spend_fp, [()], [{"fp": 1}, {"fp": 9}]),
    ("ore", "strike", strike,
     [(1, 2, 3, 4), (3, 3, 4, 9), (6, 6, 3, 1), (9, 9, 5, 5), (5, 5, 5, 10), (2, 2, 2, 8), (7, 7, 7, 7)], [{}]),
    ("ore", "shock", wound(ore.apply_shock), [()], BOXES),
    ("ore", "killing", wound(ore.apply_killing), [()], BOXES),
]

# Python named these as table bookkeeping and never decided them, so there is no before.
NEW = {
    "d20": {"spend_slot"}, "fifth": {"spend_hit_die", "rest"}, "tiny": {"wound", "fallen"},
    "icrpg": {"milestone"}, "gurps": {"award_points"}, "ore": {"buy_die"},
}
OTHER = ("d20.attack", "d20.damage", "fifth.attack", "fifth.damage", "fourth.attack",
         "osr.attack", "icrpg.wear", "gurps.contest", "gurps.injury", "ore.strike")


class Requirement24(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        overlay = patch.object(systems, "OVERLAY_DIR", Path(folder.name))
        overlay.start()
        self.addCleanup(overlay.stop)
        self.store = StateStore(enable_mirror=False)
        self.addCleanup(self.store.close)

    def table(self, ruleset, name, sheet, runtime=None, **other):
        scene = {
            "id": name, "title": "Hall", "ruleset": ruleset, "starting_location": "hall",
            "locations": [{"id": "hall", "name": "Hall"}],
            "party": [
                {"id": "mara", "name": "Mara", "hp": 10, "max_hp": 10, "ac": 12,
                 "to_hit": 2, "damage": "1d6", **sheet},
                {"id": "bo", "name": "Bo", "hp": 10, "max_hp": 10, "ac": 11, **MARA, **other},
            ],
        }
        built = Scenario.from_dict(scene).build_campaign(name, seed=7, pinned_runtime=runtime)
        built.seed, built.deterministic, built.play_source = 7, True, "human"
        built.scenario_revision = self.store.upsert_scenario_version(name, scene, source="play")
        self.store.create_campaign(built)
        return Engine(built, store=self.store, roller=FakeRoller())

    def balance(self, engine, seat, key, value=None):
        """Read a balance, or set one before a case."""
        ensure_executor(engine)
        runner = TableRunner(engine)
        runner.ensure_actor(seat)
        if value is None:
            return runner.amount(key, seat)
        if key in runner.linked:
            # The sheet is the one place this number is kept.
            engine.campaign.entities[seat].data[key] = value
            return value
        runner.values[seat, key] = value
        engine.campaign.procedure_state["values"] = {
            json.dumps(row): amount for row, amount in runner.values.items()}
        return value

    def test_requirement_24_every_moved_decision_is_compared_or_named_new(self):
        compared = {}
        for family, decision, *_rest in ROWS:
            compared.setdefault(family, set()).add(decision)
        self.assertEqual(set(compared), set(FAMILIES))
        for family in FAMILIES:
            shipped = json.loads((ROOT / "core" / "wave3" / f"{family}.json").read_text())
            moved = {row["id"] for row in shipped["procedures"]}
            self.assertEqual(moved - NEW.get(family, set()), compared[family], family)
            self.assertLessEqual(NEW.get(family, set()), moved)

    def family(self, family):
        """Play every row of one family on both sheets."""
        for at, sheet in enumerate(SHEETS):
            for _family, decision, before, faces, states in (r for r in ROWS if r[0] == family):
                engine = self.table(family, f"{family}-{decision}-{at}", sheet)
                for number, (face, state) in enumerate((f, s) for f in faces for s in states):
                    with self.subTest(sheet=at, decision=decision, faces=face, state=state):
                        self.compare(engine, decision, before, sheet, face, state, number)

    def test_requirement_24_d20_decisions_match_the_old_rule(self):
        self.family("d20")

    def test_requirement_24_fifth_decisions_match_the_old_rule(self):
        self.family("fifth")

    def test_requirement_24_fourth_decisions_match_the_old_rule(self):
        self.family("fourth")

    def test_requirement_24_osr_decisions_match_the_old_rule(self):
        self.family("osr")

    def test_requirement_24_tiny_decisions_match_the_old_rule(self):
        self.family("tiny")

    def test_requirement_24_icrpg_decisions_match_the_old_rule(self):
        self.family("icrpg")

    def test_requirement_24_gurps_decisions_match_the_old_rule(self):
        self.family("gurps")

    def test_requirement_24_ore_decisions_match_the_old_rule(self):
        self.family("ore")

    def compare(self, engine, decision, before, sheet, faces, state, number):
        # Nobody carries a wound from the case before into this one.
        for seat in ("mara", "bo"):
            engine.campaign.entities[seat].data.update(hp=10, conditions=[])
        for key, value in state.items():
            seat, key = ("bo", "hp") if key == "other_hp" else ("mara", key)
            self.balance(engine, seat, key, value)
        if decision.startswith("effort_d"):
            self.balance(engine, "mara", "effort_die", int(decision[8:]))
        expected = before(sheet, faces, state)
        engine.roller = FakeRoller(faces)
        command = {"type": "kernel_action", "actor": "mara", "action": decision,
                   "command_id": f"{decision}-{number}"}
        if f"{engine.campaign.ruleset}.{decision}" in OTHER:
            command["target"] = "bo"
        with core_bridge.python_gameplay_disabled():
            played = execute_action(command, engine)
        outputs = played.get("outputs") or {}
        for key, value in expected.items():
            if key == "other_hp":
                got = self.balance(engine, "bo", "hp")
            elif key.startswith("_") or key not in outputs:
                got = self.balance(engine, "mara", key.lstrip("_"))
            else:
                got = outputs[key]
            self.assertEqual(got, value, key)
        self.assertEqual(engine.roller.queue, [] if "ultimate" not in state or state["ultimate"]
                         else list(faces[1:]))

    def fight(self, ruleset, name, faces, sheet, commands, card=None, runtime=None):
        """Play commands against one enemy and return each result with both seats' health."""
        engine = self.table(ruleset, name, sheet, runtime)
        engine.campaign.entities["rat"] = Entity(id="rat", name="Rat", kind="enemy", data={
            "hp": 40, "max_hp": 40, "ac": 13, "to_hit": 3, "damage": "1d4", "location": "hall",
            "pool": 4, "soak": 2})
        engine.campaign.entities["mara"].data.update(card or {})
        engine.roller = FakeRoller(faces)
        seen = []
        for number, kind in enumerate(commands):
            command = {"type": kind, "actor": "mara", "command_id": f"{kind}-{number}"}
            if kind == "attack":
                command["target"] = "rat"
            guard = core_bridge.python_gameplay_disabled() if runtime is None else nullcontext()
            with guard:
                try:
                    played = execute_action(command, engine)
                    told = {key: played.get(key) for key in ("result", "hit", "damage")}
                except EngineError as exc:
                    told = str(exc)
            people = engine.campaign.entities
            seen.append((told, people["rat"].hp, people["mara"].hp, len(engine.roller.queue)))
        return seen

    def before_and_after(self, ruleset, name, faces, sheet, commands, card=None):
        new = self.fight(ruleset, f"{name}-new", faces, sheet, commands, card)
        old = self.fight(ruleset, f"{name}-old", faces, sheet, commands, card, {"kind": "legacy"})
        self.assertEqual(new, old)
        return new

    def test_requirement_24_a_blow_and_its_answer_match_the_old_fight(self):
        for ruleset in sorted(systems.PROFILES):
            if systems.PROFILES[ruleset]["family"] == "storyteller":
                continue
            for face, answer in ((1, 9), (10, 9), (11, 1), (11, 8), (11, 9), (20, 20)):
                with self.subTest(ruleset=ruleset, face=face, answer=answer):
                    self.before_and_after(ruleset, f"{ruleset}-{face}-{answer}",
                                          [face, 4, answer, 3, 3], MARA, ("attack", "resolve"))

    def test_requirement_24_a_storyteller_blow_matches_the_old_pools(self):
        faces = [10, 7, 8, 1, 6, 9, 10, 2, 7, 6, 10, 3, 8, 9, 1, 4, 7, 6, 5, 2, 9, 9, 3, 8, 7]
        for ruleset in ("storyteller", "vampire-masquerade", "world-of-darkness"):
            for wounds in (None, 0, 1, 3, 5, 6, 7):
                with self.subTest(ruleset=ruleset, wounds=wounds):
                    card = {"pool": 5, "soak": 1, "health_marked": wounds}
                    with patch.object(systems, "OVERLAY_DIR", SHIPPED):
                        seen = self.before_and_after(
                            ruleset, f"{ruleset}-{wounds}", faces, MARA, ("attack",), card)
                    if wounds == 7:
                        self.assertIn("incapacitated", seen[0][0])

    def test_requirement_24_a_new_table_never_asks_the_python_rules(self):
        """Every runnable profile, every shared command, with the old deciders watched."""
        asked = []

        def watch(module, name):
            old = getattr(module, name)

            def called(*args, **kwargs):
                asked.append(f"{module.__name__}.{name}")
                return old(*args, **kwargs)
            patcher = patch.object(module, name, called)
            patcher.start()
            self.addCleanup(patcher.stop)

        deciders = [importlib.import_module(f"dmcore.engines.{row.name}")
                    for row in pkgutil.iter_modules(engines.__path__)
                    # A Frame reads its role bonus for the desk. Its moves run on the pin.
                    if row.name not in ("common", "quorum")]
        for module in deciders:
            for name, value in inspect.getmembers(module, inspect.isfunction):
                if value.__module__ == module.__name__ and not name.startswith("_"):
                    watch(module, name)
        for name in ("resolve_attack", "resolve_check"):
            watch(rules, name)
        watch(engine_module, "attack_hits")

        commands = ("check", "opposed", "attack", "resolve", "roll_round", "strike", "look",
                    "glance", "study", "damage", "heal")
        book_only = set()
        with patch.object(systems, "OVERLAY_DIR", SHIPPED):
            profiles = [row["id"] for row in systems.list_profiles()]
            self.assertGreaterEqual(len(profiles), 27)
            for ruleset in profiles:
                try:
                    self.table(ruleset, ruleset, MARA)
                except ValueError:
                    book_only.add(ruleset)
                    continue
                for kind in commands:
                    with self.subTest(ruleset=ruleset, command=kind):
                        engine = self.table(ruleset, f"{ruleset}-{kind}", MARA)
                        engine.campaign.entities["rat"] = Entity(
                            id="rat", name="Rat", kind="enemy",
                            data={"hp": 40, "max_hp": 40, "ac": 5, "to_hit": 2,
                                  "damage": "1d4", "location": "hall"})
                        engine.roller = FakeRoller([15] * 30)
                        asked.clear()
                        refused = None
                        steps = ["attack", kind] if kind == "resolve" else [kind]
                        for step in steps:
                            command = {
                                "type": step, "actor": "mara", "command_id": step, "amount": 2,
                                "target": "bo" if step == "opposed" else "rat",
                                "ability": "Guns", "dc": 12,
                            }
                            with core_bridge.python_gameplay_disabled():
                                try:
                                    execute_action(command, engine)
                                except EngineError:
                                    pass
                                except ProcedureError:
                                    refused = command
                        self.assertEqual(asked, [])
                        if refused:
                            # Only a book without that rule gets this far, and it says no.
                            with self.assertRaises(EngineError):
                                execute_action(refused, engine)
                            self.assertEqual(asked, [])
        self.assertEqual(book_only, {"deathtodice", "ui-smoke-rites"})

    def test_requirement_24_published_actions_and_the_sheet_share_one_hit_point_total(self):
        """A blow, a published action, healing and the page all read the same number."""
        for family in ("d20", "fifth", "fourth", "osr", "ore", "gurps"):
            with self.subTest(family=family), core_bridge.python_gameplay_disabled():
                engine = self.table(family, f"{family}-one-total", MARA, hp=140, max_hp=150)
                people = engine.campaign.entities
                hurt = {"ore": "strike", "gurps": "injury"}.get(family, "attack")
                engine.roller = Roller(seed=7)
                for number in range(20):
                    execute_action({"type": "kernel_action", "actor": "mara", "action": hurt,
                                    "target": "bo", "command_id": f"hurt-{number}"}, engine)
                    if people["bo"].hp < 140:
                        break
                left = people["bo"].hp
                self.assertLess(left, 140)
                self.assertEqual(self.balance(engine, "bo", "hp"), left)
                for kind, after in (("damage", left - 10), ("heal", left - 5)):
                    execute_action({"type": kind, "target": "bo", "command_id": kind,
                                    "amount": 10 if kind == "damage" else 5}, engine)
                    self.assertEqual(self.balance(engine, "bo", "hp"), after)
                replayed = replay_playthrough(self.store, engine.campaign.id)
                self.assertTrue(replayed["ok"], replayed.get("divergences"))
                again = Engine(self.store.load_campaign(engine.campaign.id), store=self.store)
                self.assertEqual(self.balance(again, "bo", "hp"), left - 5)

    def test_requirement_24_spent_dice_and_surges_stay_on_the_sheet(self):
        for family, action, held, healed in (("fifth", "spend_hit_die", "hit_dice", 1),
                                             ("fourth", "spend_surge", "surges", 5)):
            for hp, cap in ((8, 20), (20, 20)):
                with self.subTest(family=family, hp=hp), core_bridge.python_gameplay_disabled():
                    engine = self.table(family, f"{family}-{hp}-rest",
                                        {**MARA, "hp": hp, "max_hp": cap, held: 12})
                    mara = engine.campaign.entities["mara"]
                    execute_action({"type": "kernel_action", "actor": "mara", "action": action,
                                    "command_id": "rest"}, engine)
                    self.assertEqual((mara.hp, mara.data[held]), (min(cap, hp + healed), 11))

    def test_requirement_24_a_character_at_no_hit_points_may_only_ask_about_them(self):
        """A death save is for someone who is down. Nothing else is, nor is it for the dead."""
        for family, allowed in (("fifth", {"death_save"}), ("d20", {"hit_points"}),
                                ("tiny", {"fallen"}), ("icrpg", {"dying"}),
                                ("fourth", {"spend_surge", "bloodied"}), ("osr", set())):
            with self.subTest(family=family), core_bridge.python_gameplay_disabled():
                engine = self.table(family, f"{family}-down", MARA)
                mara = engine.campaign.entities["mara"]
                execute_action({"type": "damage", "target": "mara", "amount": 99,
                                "command_id": "fall"}, engine)
                self.assertEqual((mara.hp, mara.conditions), (0, ["down"]))

                def offered():
                    return {row["id"] for row in panel(engine, mara)["actions"]
                            if not row["blocked"] and row["id"] != "end-turn"}
                self.assertEqual(offered(), allowed)
                with self.assertRaises(EngineError):
                    execute_action({"type": "kernel_action", "actor": "mara", "action": "attack",
                                    "target": "bo", "command_id": "no"}, engine)
                if family == "fourth":
                    execute_action({"type": "kernel_action", "actor": "mara",
                                    "action": "spend_surge", "command_id": "up"}, engine)
                    self.assertEqual((mara.hp, mara.conditions), (2, []))
                mara.data.update(hp=0, conditions=["dead"])
                self.assertEqual(offered(), set())

    def test_requirement_24_a_refused_decision_changes_nothing_and_a_run_replays(self):
        engine = self.table("fourth", "fourth-refusal", {**MARA, "hp": 4})
        with core_bridge.python_gameplay_disabled():
            engine.roller = FakeRoller()
            spend = {"type": "kernel_action", "actor": "mara", "action": "spend_surge",
                     "command_id": "surge"}
            self.assertEqual(execute_action(spend, engine)["outputs"]["hp"], 6)
            before = engine.campaign.state_signature()
            with self.assertRaises(EngineError):
                execute_action({**spend, "command_id": "surge-2"}, engine)
            self.assertEqual(engine.campaign.state_signature(), before)
            self.assertTrue(execute_action(spend, engine)["duplicate"])
            self.assertEqual(engine.campaign.state_signature(), before)
            replayed = replay_playthrough(self.store, engine.campaign.id)
            self.assertTrue(replayed["ok"], replayed.get("divergences"))


if __name__ == "__main__":
    unittest.main()
