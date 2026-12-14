"""The playable run for the homepage: the Slipway, up to and including the Red Townsman.

Everything the browser shows is settled here, by the real Dicebound engine. The
explorer plays the engine in memory, one action at a time, from every position the
visitor can reach, and writes down what each d20 result does: the roll bands, the
pool points spent, the harm dealt and taken, the journal entries that open, and the
position each outcome leads to. The browser only picks a face; it never decides.

Three honest simplifications, all stated on the page:
  * the four d4 of each round's pool, the Townsman's swing d20, the d6 that picks his attack,
    his damage die and the Red Die read from a short fixed script (so the position graph is
    finite, and every number in it is one the engine produced, in the engine's own roll order);
  * Charles's own damage dice are fixed per weapon; only the d20 is the visitor's;
  * Charles's Body is tracked by the browser from the harm each outcome records.

What is *not* a simplification: which verbs a fight shuts out. That is never decided here or
on the page. Every position records ``Engine.phase("pc")`` (the combat lock, D-033), every verb
carries the engine's own ``verb_phase`` tag, and the page only shows what the engine says.
"""
from __future__ import annotations

import copy
import json
import re
import sys
from pathlib import Path

ENGINE_DIR = Path(__file__).resolve().parent.parent / "engine"
sys.path.insert(0, str(ENGINE_DIR))

from dmcore.engine import CombatLockError, Engine, KnifeNotMentionedError, die_kind  # noqa: E402
from dmcore.gate import Gate  # noqa: E402
from tests._util import FakeRoller  # noqa: E402

MAX_HP = 15

# ---- the dice script ---------------------------------------------------------------
# Pool dice are (iron, glass, bone, ash). Faces: iron 1,2 Brawn / 3 Finesse; glass 1
# Finesse / 2,3 Vision; bone 1,2 Insight; ash 1,2 Brawn. A 4 is a blank.
PREP_POOLS = {1: (4, 2, 1, 4), 2: (1, 2, 2, 4), 3: (3, 1, 4, 2), 4: (2, 3, 1, 1)}
FIGHT_POOLS = [(1, 1, 3, 4), (3, 2, 3, 4)]
# The Townsman's d20, his attack-choice d6 (1-5 Strike, 6 Heavy Blow), the damage die of the
# attack that picks (1d4 for a Strike, 1d6+1 for a Heavy Blow) and the Red Die, by fight round
# (repeating). The roll order is the engine's: pool, d20, choice at the roll; damage, Red Die at the blow.
SWINGS = [(11, 3, 3, 19), (13, 6, 4, 17)]
POOL_FIGHT = 5  # the Townsman is in the fog from this roll: the pools alternate from here
FIGHT_FROM = 6  # the roll that can carry the first swing
# Charles's own damage dice, by ability.
DAMAGE_DIE = {"quick_slash": 2}
# The Red Die behind the Sanity Charles loses taking the knife: the same face as the first blow's, a Sign that
# leaves nothing behind (so the state graph stays the finite one the scripted dice promise).
SANITY_RED = SWINGS[0][3]


def pool_dice(roll):
    if roll < POOL_FIGHT:
        return PREP_POOLS[roll]
    return FIGHT_POOLS[(roll - POOL_FIGHT) % len(FIGHT_POOLS)]


def swing_dice(roll):
    return SWINGS[(roll - FIGHT_FROM) % len(SWINGS)]


class ScriptError(RuntimeError):
    pass


class Script(FakeRoller):
    """A roller that refuses to invent a die: every roll must have been scripted."""

    def roll(self, formula):
        if not self.queue:
            raise ScriptError(f"unscripted roll {formula!r}")
        return super().roll(formula)


# ---- one engine, driven through the player's own verbs -----------------------------
class Sim:
    def __init__(self, scenario):
        self.campaign = scenario.build_campaign("homepage")
        self.roller = Script()
        self.engine = Engine(self.campaign, store=None, roller=self.roller, persist=False)
        self.pc = self.engine._resolve("pc")
        self.foe = self.campaign.entities["enemy-Red Townsman"]
        self.rolls = 0
        self.ended = None  # "won" or "dead"

    def clone(self):
        return copy.deepcopy(self)

    # -- read the world ------------------------------------------------------------
    @property
    def scene(self):
        return self.engine._scene(self.pc)

    def pool(self):
        return dict(self.pc.data.get("pool") or {})

    def can_pay(self, cost):
        pool = self.pool()
        return all(pool.get(k, 0) >= n for k, n in cost.items())

    def fighting(self):
        return bool(self.scene.get("threat")) and self.foe.alive() and self.foe.data.get("location")

    def pending(self):
        return self.pc.data.get("pending_attack")

    def captain_here(self):
        return self.engine.captain_state("pc") == "here"

    def items(self):
        return [str(i.get("id")) for i in self.pc.data.get("inventory") or []]

    def hands(self):
        return [str(h) for h in self.pc.data.get("hands") or []]

    def ready(self, item):
        return self.engine._hand_ready(self.pc, item)

    def board_here(self):
        board = self.campaign.entities.get("nail-board")
        return board is not None and board.data.get("at") == self.campaign.current_location \
            and not board.data.get("broken") and int(board.data.get("uses", 1) or 0) > 0

    def journal(self):
        return [j["id"] for j in self.engine.journal_for("pc")]

    # -- act -----------------------------------------------------------------------
    def run(self, queue, fn, spare=0):
        """Queue exactly these dice, run `fn`, and insist they were used (bar `spare`)."""
        self.roller.queue = list(queue)
        before = len(self.engine._results)
        out = fn()
        left = len(self.roller.queue)
        if left > spare:
            raise ScriptError(f"{left} scripted dice were not used")
        self.unused = left
        self.roller.queue = []
        return out, self.engine._results[before:]


def new_sim(scenario):
    sim = Sim(scenario)
    _, rows = sim.run(pool_dice(1), lambda: sim.engine.roll_round())
    sim.first_rows = rows
    sim.first_clock = _clock_lines(rows, sim.engine)
    sim.rolls = 1
    sim.run([], lambda: sim.engine.glance())
    return sim


# ---- the verbs --------------------------------------------------------------------
CLASS = {"fail": "f", "partial": "p", "success": "s", "crit": "c"}
FOE = "red townsman"

# What each verb is called, what it costs and how the page presents it.
OPTIONS = {
    "letter": {"t": "Read Jamerson’s letter", "kind": "read"},
    "ask": {"t": "Question the skiffman", "kind": "read"},
    "study": {"t": "Examine the seal", "kind": "check", "c": {"Vision": 1}},
    "recall": {"t": "Recall where he has seen the mark", "kind": "act", "c": {"Insight": 1}},
    # D-034: asking is Insight (1 point, DC 12); once he has refused, Brawn (1 point, DC 12) forces it from him.
    "knife": {"t": "Ask the skiffman for his knife", "kind": "check", "c": {"Insight": 1}},
    "force": {"t": "Force it from him", "kind": "check", "c": {"Brawn": 1}},
    "ready": {"t": "Ready the fisher’s knife", "kind": "act"},
    "swing": {"t": "Swing the nail board", "kind": "check", "c": {"Brawn": 1}},
    "fist": {"t": "Punch the Townsman", "kind": "check", "c": {"Brawn": 1}},
    "slash": {"t": "Quick slash with the knife", "kind": "act", "c": {"Finesse": 1}},
    "block": {"t": "Block", "kind": "check", "c": {"Brawn": 1}},
    "dodge": {"t": "Dodge", "kind": "check", "c": {"Finesse": 1}},
    "cover": {"t": "Take cover", "kind": "check", "c": {"Vision": 1}},
    "blow": {"t": "Take what comes", "kind": "act"},
    "end": {"t": "End round", "kind": "end"},
    # Once the skiffman has gone the rounds up to the Townsman's arrival hold nothing to decide. One verb carries
    # Charles through them: the engine's roll_round, called once per round, each round's clock lines kept in order.
    "wait": {"t": "Wait a while", "kind": "end"},
}
ROUNDS_PASS = {1: "One round passes.", 2: "Two rounds pass.", 3: "Three rounds pass.", 4: "Four rounds pass."}
REACTIONS = ("block", "dodge", "cover")
# The engine verb each page option performs. Its phase (combat, noncombat, either) is the
# engine's own (`Engine.verb_phase_table`); nothing on the site decides what a fight shuts out.
ENGINE_VERB = {
    "letter": "read", "ask": "talk", "study": "study_mark", "recall": "recall_mark", "knife": "talk", "force": "talk",
    "ready": "equip", "swing": "improvise", "fist": "strike", "slash": "use_ability",
    "block": "react", "dodge": "react", "cover": "react", "blow": "resolve_pending", "end": "roll_round",
    "wait": "roll_round",
}
TAG_LETTER = {"combat": "c", "noncombat": "p", "either": "e"}
ENGINE_OPTIONS = tuple(k for k in OPTIONS if k not in ("letter", "ask"))
REACTION_NAME = {"block": "The block", "dodge": "The dodge", "cover": "The cover"}

# The engine's own line for the Townsman stepping out of the fog is the scenario note ("Corrupt townsfolk.
# Bloodshot, muttering scripture. Killing one clears the dock fog."), which gives the consequence away
# and reads as metadata. The page tells it as narration instead, from the same facts: the fog, the
# bloodshot eyes, the scripture. The consequence is left to the resolution. Keyed by the engine's line,
# so the build fails if the engine's wording moves.
ENTRANCE_LINE = ("The fog parts like a curtain. Red Townsman is here, in the fog. Corrupt townsfolk. "
                 "Bloodshot, muttering scripture. Killing one clears the dock fog.")
ENTRANCE_TEXT = ("A man steps out of the fog. His eyes are bloodshot, his lips moving through a passage of "
                 "scripture. He looks straight at Charles and keeps walking.")

# The campaign objective is the engine's own text for the aim when the game opens (D-036): "Find out where
# Jamerson was staying." It reads that way until the player reads the lodging receipt, which lies in the
# causeway bin. The demo never leaves the Slipway, so the page can show the opening wording the whole way;
# `_objective_line` fails the build if that stops being true.
def _objective_line(scenario, sim, name):
    line = " ".join(str(sim.engine.campaign.objectives[name]["description"]).split())
    fact = next(step["requires_fact"] for step in sim.engine.campaign.objectives[name]["updates"])
    # Nothing in reach of the Slipway may teach the fact that rewords the aim.
    for item in scenario.items.values():
        learns = (item.data.get("effect") or {}).get("learn") or []
        if fact in ([learns] if isinstance(learns, str) else learns):
            if item.data.get("at") == scenario.starting_location or item.id in sim.items():
                raise AssertionError(f"{item.id} teaches {fact!r} on the Slipway; the page's objective would be stale")
    return line

# Authored lines, moved from "you" to Charles. Recorded so the page can say so.
KNIFE_TEXT = {
    "s": "Charles speaks to the fear in him, and it is enough. The skiffman’s hand leaves the blade. "
         "He turns it and sets the handle in Charles’s palm. “Bring it back if the fog lets you.”",
    "p": "The skiffman hesitates. The knife stays on his belt.",
    "f": "The skiffman’s hand stays on the blade. “This is the only thing I trust in this fog. Find your own.”",
}
# The site's own wording for the barrel (the page has told it this way since the opening).
STUDY_TEXT = {
    "f": "Charles leans over the barrel. For a moment he thinks he sees a pattern in the wax. "
         "The lantern flickers, and all he can make out is a smear of red.",
    "p": "Charles leans over the barrel. A strange sigil has been pressed into the wax sealing the lid. "
         "He studies it for a moment, but its significance eludes him.",
    "s": "Charles leans over the barrel. He traces the impression in the crimson wax. The lines are too "
         "deliberate to be accidental. Someone pressed a seal into it before the wax cooled.",
}
STUDY_TEXT["c"] = STUDY_TEXT["s"]
KNIFE_TEXT["c"] = KNIFE_TEXT["s"]
# The Brawn route (D-034), the engine's `knife_force` / `knife_force_fail` / near-miss lines moved from "you" to
# Charles. A refused near miss and a miss read the same way, as in the engine (`near`): his hand holds.
FORCE_TEXT = {
    "s": "Charles takes the knife off his belt. The skiff kicks as the skiffman goes over the side, and the red "
         "water closes over him. The handle is in Charles’s hand. Something in him slips.",
    "p": "Charles’s hand misses. The knife stays on the skiffman’s belt.",
    "f": "Charles wrenches at the blade and the skiffman holds it, knuckles white on the handle. "
         "The knife stays on his belt.",
}
FORCE_TEXT["c"] = FORCE_TEXT["s"]
# What each of the engine's lines must still say for the third-person text above to be its translation.
FORCE_ENGINE = {"s": "over the side", "f": "knuckles white"}
LABEL = {"f": "Failure", "p": "Partial success", "s": "Success", "c": "Critical success",
         "h": "Hit", "m": "Miss", "d": "Done"}


def harm_word(n):
    return f"{n} harm"


def _swing_dice_for(sim):
    """The damage die and the Red Die scripted for the staged blow, after checking that it is the blow the script means."""
    pending = sim.pending()
    if not pending:
        raise Probe("no blow is staged")
    _d20, choice, dmg, red = swing_dice(sim.rolls)
    picked = pending.get("attack_choice") or {}
    if int(picked.get("face", 0)) != choice:
        raise ScriptError(f"the choice die read {picked.get('face')}, the script says {choice}")
    return dmg, red


class Probe(Exception):
    """The verb is not open to Charles from here."""


def act(sim, oid, face=None, band=None, mask=True):
    """Perform one verb on `sim`. Returns what the engine said, and the class it fell in."""
    eng = sim.engine
    pc = sim.pc
    if mask:
        pc.data["hp"] = 999  # the browser keeps Charles's Body; the engine only reports the harm
    info = {"oid": oid, "face": face}
    try:
        if oid == "end":
            token = int(pc.data.get("round_token", 0) or 0)
            expect = bool(sim.fighting()) and int(sim.scene.get("attack_from_round", 99)) <= token + 1
            nxt = sim.rolls + 1
            queue = list(pool_dice(nxt)) + (list(swing_dice(nxt)[:2]) if expect else [])
            out, rows = sim.run(queue, lambda: eng.roll_round())
            sim.rolls = nxt
            if expect != bool(sim.pending()):
                raise ScriptError("the swing did not open when expected")
            info.update(cls="d", rows=rows, pool=out, clock=_clock_lines(rows, eng))
        elif oid == "wait":
            # Round after round through the engine, nothing skipped: each is a real roll_round (fresh pool, the place's
            # clock moving), until the Townsman is on the Slipway. Only once the skiffman has gone.
            if sim.captain_here():
                raise Probe("the skiffman is still here")
            if sim.fighting():
                raise Probe("the fight is on")
            steps, rows_all = [], []
            while not sim.fighting():
                if len(steps) >= 6:
                    raise ScriptError("the fog never brought him")
                one = act(sim, "end", mask=False)
                steps.append({"r": sim.rolls, "cl": one["clock"]})
                rows_all += one["rows"]
            info.update(cls="d", rows=rows_all, clock=steps[-1]["cl"], steps=steps)
        elif oid == "study":
            out, rows = sim.run([face], lambda: eng.study_mark("pc", "barrel"))
            if out.get("already"):
                raise Probe("already seen")
            g = out["gate"]
            info.update(cls=CLASS[g["outcome"]], gate=g, rows=rows)
        elif oid == "recall":
            out, rows = sim.run([], lambda: eng.recall_mark("pc", "barrel"))
            if out.get("already"):
                raise Probe("already recalled")
            info.update(cls="d", rows=rows)
        elif oid == "knife":
            if "knife" in sim.items():
                raise Probe("already has it")
            if not eng.knife_state("pc")["mentioned"]:
                # He brings the knife up when questioned, and the page offers the ask only once Charles has questioned
                # him. The question is the engine's own free talk (it rolls and spends nothing, and the journal entries it
                # opens are the page's free read), so it is taken here, on the same sim, before the ask.
                sim.run([], lambda: eng.talk("pc", "ask"))
            out, rows = sim.run([face], lambda: eng.talk("pc", "knife", "Insight"))
            g = out["gate"]
            if out["knife_route"] != "ask" or g["ability"] != "Insight":
                raise AssertionError(f"asking for the knife ran {out['knife_route']!r}/{g['ability']}")
            want = {"s": "speak to the fear", "f": "only thing I trust"}.get(CLASS[g["outcome"]])
            if want and want not in out["text"]:
                raise AssertionError(f"the engine's ask line moved: {out['text']!r}")
            info.update(cls=CLASS[g["outcome"]], gate=g, rows=rows, out=out)
        elif oid == "force":
            if "knife" in sim.items() or not eng.knife_state("pc")["force"]:
                raise Probe("the force route is not open")
            # Taking it costs 1 Sanity, and a loss of Sanity rolls the omen table: the Red Die, scripted like the
            # one behind a blow. It is thrown only if the knife is taken (hence one spare die).
            out, rows = sim.run([face, SANITY_RED], lambda: eng.talk("pc", "knife", "Brawn"), spare=1)
            g = out["gate"]
            if out.get("granted") == "knife" and not any(r.get("kind") == "omen" for r in rows):
                raise ScriptError("the lost Sanity did not roll the omen table")
            if out["knife_route"] != "force" or g["ability"] != "Brawn":
                raise AssertionError(f"forcing the knife ran {out['knife_route']!r}/{g['ability']}")
            want = FORCE_ENGINE.get(CLASS[g["outcome"]])
            if want and want not in out["text"]:
                raise AssertionError(f"the engine's force line moved: {out['text']!r}")
            info.update(cls=CLASS[g["outcome"]], gate=g, rows=rows, out=out)
        elif oid == "ready":
            out, rows = sim.run([], lambda: eng.equip("pc", "knife"))
            info.update(cls="d", rows=rows)
        elif oid == "swing":
            out, rows = sim.run([face], lambda: eng.improvise("pc", "nail-board", "Swing", target=FOE))
            g = out["gate"]
            info.update(cls=CLASS[g["outcome"]], gate=g, rows=rows, out=out)
        elif oid == "fist":
            out, rows = sim.run([face], lambda: eng.strike("pc", FOE))
            info.update(cls="h" if out["hit"] else "m", rows=rows, out=out)
        elif oid == "slash":
            out, rows = sim.run([DAMAGE_DIE["quick_slash"]],
                                lambda: eng.use_ability("pc", "knife", "quick_slash", target=FOE))
            info.update(cls="d", rows=rows, out=out)
        elif oid in REACTIONS:
            # D-038: one counter a round. A held counter leaves the blow staged (only "take what comes" remains); a
            # failed one lands the blow in the same call, so the damage die and the Red Die are rolled right after the
            # counter's d20 and nothing is left to take. The two spare dice are the ones a held counter never throws.
            dmg, red = _swing_dice_for(sim)
            out, rows = sim.run([face, dmg, red], lambda: eng.react("pc", oid), spare=2)
            counter = out["last_counter"]
            failed = not counter["success"]
            if failed != bool(out.get("auto_resolved")) or failed != bool(counter.get("blow_lands")):
                raise ScriptError("a failed counter no longer resolves the blow in the same call (D-038)")
            if sim.unused != (0 if failed else 2):
                raise ScriptError(f"{oid}: {sim.unused} of the damage and Red Die were left over")
            if failed and (sim.pending() or not out.get("hit")):
                raise ScriptError("a failed counter left a blow to take, or the blow did not land")
            info.update(cls="f" if failed else "s", rows=rows, counter=counter, pending=out, out=out)
        elif oid == "blow":
            pending = sim.pending()
            dmg, red = _swing_dice_for(sim)
            hit = bool(pending["would_hit"])
            out, rows = sim.run([dmg, red] if hit else [], lambda: eng.resolve_pending("pc"),
                                spare=0)
            info.update(cls="h" if out["hit"] else "m", rows=rows, out=out)
        else:
            raise ValueError(oid)
    except (ScriptError, Probe):
        raise
    except Exception as exc:  # the engine refusing the verb means it is not open here
        if type(exc).__module__.startswith("dmcore"):
            raise Probe(str(exc))
        raise
    if mask:
        info["hp_lost"] = 999 - int(pc.data["hp"])
        pc.data["hp"] = MAX_HP
    else:
        info["hp_lost"] = sum(int(r.get("amount", 0)) for r in info["rows"]
                              if r.get("kind") == "damage" and r.get("target") == "pc")
    if not sim.foe.alive():
        sim.ended = "won"
    return info


def _clock_lines(rows, eng):
    lines = []
    for row in rows:
        if row.get("kind") == "clock" and row.get("line"):
            lines.append(str(row["line"]))
        if row.get("kind") == "roll_round" and row.get("clock"):
            lines.append(str(row["clock"]))
    seen, out = set(), []
    for line in lines:
        line = " ".join(line.split())
        line = ENTRANCE_TEXT if line == ENTRANCE_LINE else line
        if line not in seen:
            seen.add(line)
            out.append(line)
    return out


# ---- what each outcome says and does ------------------------------------------------
TRACKED = {"dock-barrel", "townsman-first"}
ITEM_NAME = {"knife": "Fisher’s Knife", "jamersons-letter": "Jamerson’s Letter"}


def narrate(oid, cls, info, before, after):
    """Third-person narration. Authored lines are moved from "you" to Charles; the rest is site copy."""
    out = info.get("out") or {}
    dealt = before.foe.hp - after.foe.hp
    lost = info["hp_lost"]
    if oid == "study":
        return STUDY_TEXT[cls]
    if oid == "recall":
        return "Charles has seen that mark before. He writes down where."
    if oid == "knife":
        return KNIFE_TEXT[cls]
    if oid == "force":
        return FORCE_TEXT[cls]
    if oid == "ready":
        return "Charles draws the fisher’s knife and holds it ready. It will answer from the next round."
    if oid == "swing":
        if cls == "f":
            return "Charles snatches up the nail board and swings. The blow goes wide. The board comes apart."
        word = {"p": "It glances off", "s": "It lands", "c": "It lands hard"}[cls]
        return f"Charles snatches up the nail board and swings. {word}: {harm_word(dealt)}. The board comes apart."
    if oid == "fist":
        return (f"Charles punches the Red Townsman. It lands: {harm_word(dealt)}." if cls == "h"
                else "Charles punches the Red Townsman. It misses.")
    if oid == "slash":
        return f"Charles slashes with the fisher’s knife: {harm_word(dealt)}."
    if oid in REACTIONS:
        c = info["counter"]
        name = REACTION_NAME[oid]
        if c["success"] and c["slipped"]:
            return f"{name} holds. Charles slips the blow."
        if c["success"]:
            return f"{name} holds. Armour {info['pending']['effective_ac']}, and the blow still lands."
        # A failed counter takes the hit at once (D-038): the engine's own line, then the blow it landed. The engine
        # speaks to the player; the page speaks of Charles.
        engine = str(c["text"])
        if not (engine.startswith("You failed to ") and engine.endswith(" \u2014 the blow lands.")):
            raise AssertionError(f"the engine's failed-counter line moved: {engine!r}")
        third = "Charles failed to " + engine[len("You failed to "):]
        return f"{third} The Red Townsman\u2019s {out['attack_name']} lands: {harm_word(lost)}."
    if oid == "blow":
        if out["hit"]:
            return f"The Red Townsman’s {out['attack_name']} lands: {harm_word(lost)}."
        return f"The Red Townsman’s {out['attack_name']} misses."
    if oid == "end":
        return ""
    if oid == "wait":
        return ROUNDS_PASS[len(info["steps"])]
    raise ValueError(oid)


def record(oid, cls, info, before, after, to):
    """One outcome, as the page replays it."""
    rec = {"x": narrate(oid, cls, info, before, after), "k": cls}
    if info.get("clock"):
        rec["cl"] = info["clock"]
    elif info["rows"]:
        lines = _clock_lines(info["rows"], after.engine)
        if lines:
            rec["cl"] = lines
    if info["hp_lost"]:
        rec["h"] = -info["hp_lost"]
    foe = after.foe.hp - before.foe.hp
    if foe:
        rec["f"] = foe
    san = int(after.pc.data["sanity"]) - int(before.pc.data["sanity"])
    if san:
        rec["s"] = san
    pts = sum(int(r.get("amount", 0)) for r in info["rows"] if r.get("kind") == "face_points")
    if pts:
        rec["p"] = pts
    new = [j for j in after.pc.data.get("journal_unlocked", []) if j not in before.pc.data.get("journal_unlocked", [])]
    new = [j for j in new if j in TRACKED]
    if oid in ("knife", "force"):
        # Any talk with him opens his first entry (the engine does it on every captain talk, whether or not
        # Charles has already questioned him); the page lists it only if it is new to Charles's journal.
        if "skiffman-first" not in after.pc.data.get("journal_unlocked", []):
            raise AssertionError("talking to the skiffman no longer opens his first journal entry")
        new = ["skiffman-first"] + new
    if new:
        rec["j"] = new
    # Every loss of Body or Sanity rolls the engine's omen table (Engine.damage and Engine._apply_sanity: the Red Die).
    # The page shows exactly the omen row the engine produced: the name, the tier, the authored line and the face.
    # Nothing here makes one up, and a loss that did not roll one stops the build.
    omen = next((r for r in info["rows"] if r.get("kind") == "omen"), None)
    if (info["hp_lost"] or san < 0) and not omen:
        raise ScriptError(f"{oid}: Charles lost Body or Sanity and the engine rolled no omen")
    if omen and not (info["hp_lost"] or san < 0):
        raise ScriptError(f"{oid}: an omen came up with no Body or Sanity lost")
    if omen:
        rec["om"] = {"n": omen["name"], "l": omen["line"], "d": omen["d20"], "t": omen.get("tier") or ""}
    if after.ended == "won":
        rec["won"] = 1
    if info.get("steps"):  # the rounds that passed, in order: [round, [the place's lines]]
        rec["w"] = [[s["r"], s["cl"]] for s in info["steps"]]
    rec["to"] = to
    return rec


# ---- positions ----------------------------------------------------------------------
VOLATILE_PC = ("hp", "reaction_last")  # reaction_last names the staged blow by id; reactions_used is the position
COUNTERS = ("clock_round", "env_round", "token")  # the place clock has nothing left to say after round 6


def tidy(value, key=""):
    """Drop what only counts the visit (ids, tallies, the clock's age past its last beat)."""
    if isinstance(value, dict):
        out = {}
        for k, v in value.items():
            if k in ("clock_counters", "created_at", "updated_at") or (
                    key == "pending_attack" and k in ("id", "used", "last_counter")) or (
                    key == "attack_choice" and k == "roll_id"):
                continue
            out[k] = tidy(v, k)
        return out
    if isinstance(value, list):
        return [tidy(v, key) for v in value]
    if key in COUNTERS and isinstance(value, int):
        return min(value, 7)
    return value


def canon(sim):
    """What the future depends on, and nothing it does not (Body, the journal and the visit count)."""
    if sim.ended:
        return json.dumps({"_end": sim.ended})
    token = int(sim.pc.data.get("round_token", 0) or 0)
    ents = {}
    for key, ent in sim.campaign.entities.items():
        data = {k: v for k, v in ent.data.items()}
        if ent.kind == "pc":
            data = {k: v for k, v in data.items()
                    if k not in VOLATILE_PC and k not in ("face_points", "scenes") and not k.startswith("journal")}
            ready = data.get("hand_ready") or {}
            data["hand_ready"] = {k: max(0, int(v) - token) for k, v in ready.items()}
            data.pop("round_token", None)
        ents[key] = data
    scene = dict(sim.scene)
    afr = scene.pop("attack_from_round", None)
    scene["attack_from"] = None if afr is None else max(0, int(afr) - token)
    scene["clock_round"] = min(int(scene.get("clock_round", 0) or 0), 7)
    scene.pop("combat_round", None)
    if sim.fighting():  # the barrel is no longer in play, and a knife left in the pack is not either
        scene.pop("marks_seen", None)
        scene.pop("marks_recalled", None)
        scene.pop("knife_refused", None)
        pc = ents[sim.pc.id]
        # The engine lets Charles ready a pack knife in the stand-off (not once a swing is open), and the stand-off
        # that follows the blow offers it again, so a knife in the pack is part of the position even while a swing is open.
        keep = set(sim.hands()) | ({"knife"} & set(sim.items()))
        pc["inventory"] = [i for i in pc.get("inventory") or [] if i.get("id") in keep]
        pc.pop("discovered_items", None)
        if "knife" not in keep:
            ents.pop("knife", None)
    ents["_scene"] = scene
    ents = tidy(ents)
    ents["_roll"] = sim.rolls if sim.rolls < POOL_FIGHT else POOL_FIGHT + (sim.rolls - POOL_FIGHT) % len(FIGHT_POOLS)
    ents["_loc"] = sim.campaign.current_location
    ents["_end"] = sim.ended
    return json.dumps(ents, sort_keys=True, default=str)


# ---- the explorer -------------------------------------------------------------------
def candidates(sim):
    if sim.ended:
        return []
    if sim.pending():
        return list(REACTIONS) + ["blow"]
    if sim.fighting():
        # equip is a combat verb: open in the stand-off, refused once a swing is open (above)
        ready = ["ready"] if "knife" in sim.items() and "knife" not in sim.hands() else []
        return ["swing", "fist", "slash"] + ready + ["end"]
    seen = "barrel" in (sim.scene.get("marks_seen") or [])
    recalled = "barrel" in (sim.scene.get("marks_recalled") or [])
    out = ["letter"]
    if sim.captain_here():
        out += ["ask"]
        if "knife" not in sim.items():
            # the ask always; the force only once the engine says he has refused (an unaffordable try is not offered)
            out += ["knife"] + (["force"] if sim.engine.knife_state("pc")["force"] else [])
    if not seen:
        out.append("study")
    elif not recalled:
        out.append("recall")
    if "knife" in sim.items() and "knife" not in sim.hands():
        out.append("ready")
    return out + (["end"] if sim.captain_here() else ["wait"])


META = {}  # per verb: the ability that adds to the d20, and what it is rolled against


def classify(sim, oid):
    """Return (band string, mod, dc) for a verb that asks for a d20, or None."""
    info = act(sim.clone(), oid, 10)
    eng = sim.engine
    if oid == "fist":
        out = info["out"]
        META.setdefault(oid, {"ab": "", "vs": "armour"})
        crit, fumble, _ = eng._hit_bounds()
        to_hit = 0
        code = lambda n: "h" if attack_hits(n, to_hit, out["ac"], crit=crit, fumble=fumble) else "m"
        return "".join(code(n) for n in range(1, 21)), to_hit, int(out["ac"])
    if oid in REACTIONS:
        c = info["counter"]
        META.setdefault(oid, {"ab": c["ability"] or "", "vs": "the blow"})
        gate = Gate(base=int(c["dc"]), proficiency=int(c["proficiency"]), excess=int(c["excess"]), omen=int(c["omen"]))
        code = lambda n: "s" if gate.resolve(n).outcome in ("success", "crit") else "f"
        return "".join(code(n) for n in range(1, 21)), gate.proficiency + gate.excess - gate.omen, int(c["dc"])
    g = info["gate"]
    META.setdefault(oid, {"ab": g["ability"] or "", "vs": "difficulty"})
    gate = Gate(base=int(g["effective_dc"]), proficiency=int(g["proficiency"]), excess=int(g["excess"]),
                omen=int(g["omen"]), partial=int(g["partial"]), crit_at=int(g["crit_at"]))
    code = lambda n: CLASS[gate.resolve(n).outcome]
    mod = gate.proficiency + gate.excess - gate.omen
    return "".join(code(n) for n in range(1, 21)), mod, int(g["effective_dc"])


from dmcore.engine import attack_hits  # noqa: E402

ROLLS = {"study", "knife", "force", "swing", "fist", "block", "dodge", "cover"}


POOL_ORDER = ("Brawn", "Finesse", "Vision", "Insight")
FREE = {"letter": ["jamerson-letter"], "ask": ["skiffman-first", "skiffman-gone"]}


def points(pool):
    return [int(pool.get(name, 0) or 0) for name in POOL_ORDER]


def spec(bands):
    """'ffffpppsss' as the face each class starts on: f1p5s8."""
    out, last = "", ""
    for face, code in enumerate(bands, 1):
        if code != last:
            out += f"{code}{face}"
            last = code
    return out


class Graph:
    def __init__(self, scenario):
        self.scenario = scenario
        self.keys = {}
        self.nodes = []
        self.recs = []
        self.rec_ids = {}
        self.todo = []
        self.defence = 0
        self.phases = {}  # node id -> Engine.phase("pc"), exactly as the engine reported it

    def rec_id(self, rec):
        body = {k: v for k, v in rec.items() if k != "to"}
        text = json.dumps(body, sort_keys=True)
        rid = self.rec_ids.get(text)
        if rid is None:
            rid = self.rec_ids[text] = len(self.recs)
            self.recs.append(body)
        return rid

    def visit(self, sim):
        key = canon(sim)
        nid = self.keys.get(key)
        if nid is None:
            nid = self.keys[key] = len(self.nodes)
            self.nodes.append(None)
            self.todo.append((nid, sim))
        return nid

    def option(self, sim, oid):
        if oid in FREE:
            return [oid]
        if oid in ROLLS:
            try:
                bands, mod, dc = classify(sim, oid)
            except Probe:
                return None
            outs = []
            paid = None
            for code in dict.fromkeys(bands):
                faces = [i + 1 for i, ch in enumerate(bands) if ch == code]
                body = None
                for face in dict.fromkeys((faces[0], faces[-1])):
                    t = sim.clone()
                    info = act(t, oid, face, band=code)
                    if info["cls"] != code:
                        raise AssertionError(f"{oid} d20 {face}: engine says {info['cls']}, bands say {code}")
                    rec = record(oid, code, info, sim, t, 0)
                    rec.pop("to")
                    spent = self.paid(sim, t)
                    if paid is not None and spent != paid:
                        raise AssertionError(f"{oid}: the cost changes with the d20 ({paid} / {spent})")
                    paid = spent
                    if body is None:
                        body, to = rec, self.visit(t)
                    elif rec != body:
                        raise AssertionError(f"{oid} {code}: d20 {faces[0]} and {faces[-1]} differ")
                outs.append([code, self.rec_id(body), to])
            return self.priced([oid, spec(bands), mod, dc, outs], paid)
        t = sim.clone()
        try:
            info = act(t, oid)
        except Probe:
            return None
        rec = record(oid, "d", info, sim, t, 0)
        rec.pop("to")
        return self.priced([oid, "", 0, 0, [["d", self.rec_id(rec), self.visit(t)]]], self.paid(sim, t))

    @staticmethod
    def paid(before, after):
        """What the engine took from the round's pool for this verb (a new round re-rolls it, so it has no cost)."""
        return [b - a for b, a in zip(points(before.pool()), points(after.pool()))]

    @staticmethod
    def priced(option, paid):
        """Append what this position really pays when the verb's own price is not what it takes here
        (a bare fist is 1 Brawn *or* 1 Finesse: the engine takes the first the pool can pay)."""
        oid = option[0]
        if oid in ("end", "wait"):
            return option
        want = [int(OPTIONS[oid].get("c", {}).get(name, 0)) for name in POOL_ORDER]
        if paid != want:
            if min(paid) < 0:
                raise AssertionError(f"{oid} gave points back: {paid}")
            option.append(paid)
        return option

    def view(self, sim):
        if sim.ended:
            return {"e": sim.ended, "f": 0}
        node = {"r": sim.rolls, "p": points(sim.pool()), "o": points(sim.pc.data.get("pool_at_roll") or {})}
        if sim.fighting():
            node["f"] = sim.foe.hp
        if sim.captain_here():
            node["c"] = 1
        elif not sim.fighting() and sim.engine.captain_state("pc") == "overboard":
            node["v"] = 1  # the knife was forced from him and he went over the side (D-034)
        hands = [[ITEM_NAME.get(h, h), 1 if sim.ready(h) else 0] for h in sim.hands()]
        if hands:
            node["h"] = hands
        pend = sim.pending()
        if pend:
            pick = pend.get("attack_choice") or {}
            node["s"] = [pend["d20"], pend["total"], pend["effective_ac"], 1 if pend["would_hit"] else 0,
                         pick.get("row", 0), pick.get("face", 0)]
            if not self.defence:
                self.defence = max(int(r.get("defence", 0)) for r in pend["reactions"])
            # One counter a round (D-038): the engine says when it has been used, and why no more is on offer.
            if sim.engine.phase("pc")["reaction"]["code"] == "spent":
                node["x"] = 1
        if "knife" in sim.items() and "knife" not in sim.hands() and not sim.fighting():
            node["k"] = 1
        if sim.board_here():
            node["w"] = 1
        return node

    def run(self, limit=5000):
        self.visit(new_sim(self.scenario))
        while self.todo:
            nid, sim = self.todo.pop()
            node = self.view(sim)
            self.phases[nid] = sim.engine.phase("pc")
            if not sim.ended:
                node["a"] = [o for o in (self.option(sim, oid) for oid in candidates(sim)) if o]
            self.nodes[nid] = node
            if len(self.nodes) > limit:
                raise RuntimeError("the graph is not closing")
        return self


# ---- the end of Charles ------------------------------------------------------------
def death(scenario):
    """What the engine says when a blow takes the last of Charles's Body."""
    sim = new_sim(scenario)
    for roll in range(2, FIGHT_FROM):
        sim.run(pool_dice(roll), lambda: sim.engine.roll_round())
        sim.rolls = roll
    sim.run(list(pool_dice(FIGHT_FROM)) + list(swing_dice(FIGHT_FROM)[:2]), lambda: sim.engine.roll_round())
    sim.rolls = FIGHT_FROM
    sim.pc.data["hp"] = 1
    _d20, _choice, dmg, red = swing_dice(FIGHT_FROM)
    _, rows = sim.run([dmg, red], lambda: sim.engine.resolve_pending("pc"))
    line = next(r["line"] for r in rows if r.get("kind") == "death")
    if sim.campaign.status != "lost" or "dead" not in sim.pc.data.get("conditions", []):
        raise AssertionError("the engine no longer ends the run when Body reaches 0")
    # The engine speaks to the player; the page speaks of Charles.
    third = line.replace("The last of your strength goes. You die.", "The last of his strength goes. Charles dies.")
    if third == line:
        raise AssertionError(f"new death line: {line!r}")
    return {"line": third, "engine": line, "status": sim.campaign.status,
            "conditions": list(sim.pc.data.get("conditions", []))}


# ---- proof ---------------------------------------------------------------------------
def free_unlocks(scenario):
    """What reading the letter and questioning the skiffman open in the journal, straight from the engine."""
    found = {}
    sim = new_sim(scenario)
    before = set(sim.pc.data.get("journal_unlocked", []))
    sim.run([], lambda: sim.engine.read("pc", "jamersons-letter"))
    found["letter"] = [j for j in sim.pc.data["journal_unlocked"] if j not in before]
    sim = new_sim(scenario)
    before = set(sim.pc.data.get("journal_unlocked", []))
    sim.run([], lambda: sim.engine.talk("pc", "ask"))
    found["ask"] = [j for j in sim.pc.data["journal_unlocked"] if j not in before]
    mapped = {"letter": ["jamerson-letter"], "ask": ["skiffman-first", "skiffman-gone"]}
    for key, ids in mapped.items():
        if sorted(found[key]) != sorted(ids):
            raise AssertionError(f"{key} now opens {found[key]}, not {ids}")
    return mapped


def verify(graph, scenario, walks=150, depth=45, seed=11):
    """Walk the page's graph against a fresh engine with real Body, and insist that they agree.

    Every step checks the outcome record, the next position and Charles's Body; free reads run
    through the engine too. This is what makes a merged position, or a masked field, safe.
    """
    import random

    rng = random.Random(seed)
    steps = 0
    finished = {"won": 0, "dead": 0}
    for _ in range(walks):
        sim = new_sim(graph.scenario)
        nid, hp, taken = 0, MAX_HP, set()
        san = int(sim.pc.data["sanity"])
        for _step in range(depth):
            node = graph.nodes[nid]
            expect = {k: v for k, v in node.items() if k not in ("a", "r")}
            got = {k: v for k, v in graph.view(sim).items() if k != "r"}
            if expect != got:
                raise AssertionError(f"position {nid} drifted from the engine:\n  page {expect}\n  engine {got}")
            if node.get("e"):
                finished["won"] += 1
                break
            options = [o for o in node["a"] if o[0] not in taken]
            # The page offers the knife only once he has brought it up; the engine is asked, not the walk.
            if not sim.engine.knife_state("pc")["mentioned"]:
                options = [o for o in options if o[0] not in ("knife", "force")]
            # Favour the fight, so the end of the run is checked as often as the opening.
            weight = [4 if o[0] in ("end", "wait", "swing", "fist", "slash") else 1 for o in options]
            opt = rng.choices(options, weights=weight)[0]
            oid = opt[0]
            if oid == "letter":
                taken.add(oid)
                sim.run([], lambda: sim.engine.read("pc", "jamersons-letter"))
                continue
            if oid == "ask":
                taken.add(oid)
                sim.run([], lambda: sim.engine.talk("pc", "ask"))
                continue
            if len(opt[4]) == 1 and not opt[1]:
                face, code = None, "d"
            else:
                face = rng.randint(1, 20)
                bands = opt[1]
                code = next(c for c, start in reversed([(m[0], int(m[1:])) for m in re.findall(r"[a-z]\d+", bands)])
                            if face >= start)
            before = sim.clone()
            try:
                info = act(sim, oid, face, band=code, mask=False)
            except Probe as exc:
                # The page offered a verb the engine refuses: say where, so a failure explains itself.
                raise AssertionError(f"walk {_ + 1} step {_step + 1}: the page offers {oid!r} at position {nid} "
                                     f"(d20 {face}), the engine refuses it: {exc}; in hand {sim.hands()}, "
                                     f"carrying {sim.items()}, mentioned "
                                     f"{sim.engine.knife_state('pc')['mentioned']}") from exc
            if face is not None and info["cls"] != code:
                raise AssertionError(f"{oid} d20 {face}: engine {info['cls']}, page {code}")
            rid, to = next((r, t) for c, r, t in opt[4] if c == code)
            rec = record(oid, code, info, before, sim, 0)
            rec.pop("to")
            if rec != graph.recs[rid]:
                raise AssertionError(f"{oid} d20 {face}: engine {rec}\n  page {graph.recs[rid]}")
            hp += rec.get("h", 0)
            san += rec.get("s", 0)
            if san != int(sim.pc.data["sanity"]):
                raise AssertionError(f"Sanity drifted: page {san}, engine {sim.pc.data['sanity']}")
            if oid == "end":
                taken.discard("none")
            steps += 1
            dead = "dead" in sim.pc.data.get("conditions", [])
            if (hp <= 0) != dead or max(hp, 0) != int(sim.pc.data["hp"]):
                raise AssertionError(f"Body drifted: page {hp}, engine {sim.pc.data['hp']}")
            if dead:
                finished["dead"] += 1
                break
            nid = to
    return steps, finished


# ---- what the engine itself allows in each phase (the combat lock, D-033) ----------------
def _topped(sim):
    """Enough of every pool point that only the rules of the phase can refuse a verb."""
    sim.pc.data["pool"] = {name: 3 for name in POOL_ORDER}
    return sim


def _verdict(sim, fn, queue=()):
    """"locked" (the combat lock), "refused" (some other rule of the engine) or "accepted"."""
    try:
        out, _ = sim.run(list(queue), fn, spare=10)
    except (ScriptError, KeyboardInterrupt):
        raise
    except CombatLockError as exc:
        return ["locked", str(getattr(exc, "player_message", None) or exc)]
    except Exception as exc:
        if not type(exc).__module__.startswith("dmcore"):
            raise
        return ["refused", str(exc)]
    return ["accepted", str(out.get("kind", "")) if isinstance(out, dict) else ""]


def phase_table(sim):
    """`Engine.phase("pc")`, trimmed to what the page uses (the verbs map is the engine's tags)."""
    ph = sim.engine.phase("pc")
    return {"phase": ph["phase"], "in_combat": ph["in_combat"], "round": ph["round"],
            "pending_attack": ph["pending_attack"], "foes": [f["name"] for f in ph["foes"]],
            "allowed": ph["allowed"], "blocked": ph["blocked"], "reason": ph["reason"]}


def _probes(sim):
    """Each page verb, tried on a clone of `sim` against the real engine."""
    e = lambda s: s.engine
    return {
        "letter": lambda s: _verdict(s, lambda: e(s).read("pc", "jamersons-letter")),
        "ask": lambda s: _verdict(s, lambda: e(s).talk("pc", "ask")),
        "study": lambda s: _verdict(s, lambda: e(s).study_mark("pc", "barrel"), [10]),
        "recall": lambda s: _verdict(s, lambda: e(s).recall_mark("pc", "barrel")),
        "knife": lambda s: _verdict(s, lambda: e(s).talk("pc", "knife", "Insight"), [10]),
        "ready": lambda s: _verdict(s, lambda: e(s).equip("pc", "knife")),
    }


def engine_lock(scenario):
    """What the engine says is open in each phase, and proof that it really refuses.

    * the engine's tag for every verb the page offers (`verb_phase`);
    * `Engine.phase("pc")` for the free Slipway, the stand-off (the Townsman in the fog, no
      swing yet) and the bracing phase (a swing is staged);
    * a probe of every non-combat verb in each phase on the real engine, with the pool topped
      up so only the lock can refuse it: in a fight each must raise CombatLockError, with
      exactly the refusal line `phase()` reports; out of a fight none may.
    The page shows these lines; it never writes its own.
    """
    free = _topped(new_sim(scenario))
    table = free.engine.verb_phase_table("pc")
    out = {"table": {v: table[v] for v in sorted(set(ENGINE_VERB.values()))}}
    out["free"] = phase_table(free)
    if out["free"]["in_combat"] or out["free"]["reason"] is not None:
        raise AssertionError("the free Slipway is already a fight")

    # Out of a fight no verb is locked (combat verbs fail for want of a foe, not of a lock).
    probes = _probes(free)
    free_probe = {oid: fn(free.clone()) for oid, fn in probes.items() if oid != "recall"}
    kept = new_sim(scenario)
    act(kept, "study", 15)
    free_probe["recall"] = probes["recall"](_topped(kept.clone()))
    combat_verbs = {
        "swing": lambda s: _verdict(s, lambda: s.engine.improvise("pc", "nail-board", "Swing", target=FOE), [10]),
        "fist": lambda s: _verdict(s, lambda: s.engine.strike("pc", FOE), [10]),
        "slash": lambda s: _verdict(s, lambda: s.engine.use_ability("pc", "knife", "quick_slash", target=FOE), [2]),
        "block": lambda s: _verdict(s, lambda: s.engine.react("pc", "block"), [10]),
        "blow": lambda s: _verdict(s, lambda: s.engine.resolve_pending("pc")),
    }
    for oid, fn in combat_verbs.items():
        free_probe[oid] = fn(free.clone())
    for oid, verdict in free_probe.items():
        if verdict[0] == "locked":
            raise AssertionError(f"{oid} is locked out of a fight: {verdict}")
    out["free_probe"] = free_probe

    def fog(extra):
        sim = new_sim(scenario)
        for oid in extra:
            act(sim, oid, 15)
        for _ in range(4):
            act(sim, "end")
        if not sim.fighting():
            raise AssertionError("the Townsman is not on the Slipway by round 5")
        return sim

    noncombat = [oid for oid, verb in ENGINE_VERB.items() if table[verb] == "noncombat"]
    for phase, step in (("stand", False), ("brace", True)):
        fresh, held = fog(()), fog(("study", "knife"))
        if step:
            act(fresh, "end")
            act(held, "end")
            if not (fresh.pending() and held.pending()):
                raise AssertionError("the Townsman's blow did not open on round 6")
        out[phase] = phase_table(fresh)
        if out[phase] != phase_table(held):
            raise AssertionError("the engine's phase differs between two Charleses in the same fight")
        if not out[phase]["in_combat"] or out[phase]["phase"] != "combat" or not out[phase]["reason"]:
            raise AssertionError(f"the engine does not call the {phase} phase combat: {out[phase]}")
        if out[phase]["pending_attack"] != step:
            raise AssertionError("phase().pending_attack disagrees with the staged blow")
        blocked = sorted(v for v, t in table.items() if t == "noncombat")
        if sorted(out[phase]["blocked"]) != blocked:
            raise AssertionError(f"phase().blocked {out[phase]['blocked']} is not the non-combat verbs {blocked}")
        probe = {}
        for oid in ("letter", "ask", "study", "knife"):
            probe[oid] = probes[oid](_topped(fresh.clone()))
        for oid in ("recall", "ready"):
            probe[oid] = probes[oid](_topped(held.clone()))
        for oid, verdict in probe.items():
            if oid in noncombat:
                if verdict != ["locked", out[phase]["reason"]]:
                    raise AssertionError(f"{oid} in the {phase} phase: expected the combat lock, got {verdict}")
            elif verdict[0] == "locked":
                raise AssertionError(f"{oid} is locked in the {phase} phase but the engine tags it {table[ENGINE_VERB[oid]]}")
        out[phase + "_probe"] = probe
    # equip: open in the stand-off, refused once a swing is open (by the pending blow, not the lock).
    if out["stand_probe"]["ready"][0] != "accepted" or out["brace_probe"]["ready"][0] != "refused":
        raise AssertionError(f"equip: {out['stand_probe']['ready']} / {out['brace_probe']['ready']}")
    return out


def lock_letter(lock, verb):
    return TAG_LETTER[lock["table"][verb]]


def check_phases(graph, lock):
    """Every position offers only what the engine's own phase allows.

    For each position: the engine's `phase("pc")` must agree that it is (or is not) a fight with
    the page's marker, and none of the verbs the position offers may be in the engine's
    `blocked` list. Verb tags come from the engine; none is written here.
    """
    seen = {"free": 0, "combat": 0}
    for nid, node in enumerate(graph.nodes):
        if node.get("e"):
            continue
        ph = graph.phases[nid]
        if ("f" in node) != ph["in_combat"]:
            raise AssertionError(f"state {nid}: the page says fight={'f' in node}, the engine says {ph['phase']}")
        seen["combat" if ph["in_combat"] else "free"] += 1
        if "s" in node:
            # The counters on offer are exactly the ones the engine still lets Charles try (one a round, D-038).
            rx = ph["reaction"]
            if (rx["code"] == "spent") != bool(node.get("x")):
                raise AssertionError(f"state {nid}: the page's spent flag disagrees with the engine's reaction {rx['code']!r}")
            if node.get("x") and not rx["spent"]:
                raise AssertionError(f"state {nid}: counter marked spent but the engine has {rx['remaining']} left")
            offered = {o[0] for o in node.get("a", []) if o[0] in REACTIONS}
            may = {r["id"] for r in rx["options"] if r["affordable"]} if rx["allowed"] else set()
            if offered != may:
                raise AssertionError(f"state {nid}: the page offers counters {sorted(offered)}, the engine allows {sorted(may)}")
        for opt in node.get("a", []):
            verb = ENGINE_VERB[opt[0]]
            row = ph["verbs"].get(verb)
            if verb in ph["blocked"] or (row is not None and not row["allowed"]):
                raise AssertionError(f"state {nid} offers {opt[0]!r} ({verb}), which the engine blocks: {ph['reason']}")
            if row is not None and TAG_LETTER[row["phase"]] != lock_letter(lock, verb):
                raise AssertionError(f"{verb}: the engine's tag changed between positions")
    if not all(seen.values()):
        raise AssertionError(f"the run does not reach both phases: {seen}")
    return seen


def engine_pool(scenario, graph):
    """Four d4 a round, from the engine: the ruleset's die count and sides, Charles's sheet, and a check
    that every position's pool is what four d4 can give (one point at most per die)."""
    from dmcore.dice import dice_shape

    sim = new_sim(scenario)
    count, sides, _cap, _budget = dice_shape(sim.engine._rules())
    dice = list(sim.pc.data.get("dice") or [])
    if (count, sides) != (4, 4):
        raise AssertionError(f"the ruleset rolls {count} d{sides} a round, not four d4")
    if len(dice) != count or any(len(d.get("faces") or []) != sides for d in dice):
        raise AssertionError("Charles's sheet is not four dice of four faces")
    sheet = []
    for die in dice:
        faces = []
        for face in die["faces"]:
            pts = {k: int(v) for k, v in (face or {}).items() if v}
            if len(pts) > 1 or any(v != 1 for v in pts.values()):
                raise AssertionError(f"die {die['id']}: a face of more than one point breaks the pool chips")
            faces.append(next(iter(pts), None))
        sheet.append({"id": die["id"], "faces": faces})
    # the first round, as the engine rolled it: four dice, each a d4
    shown = next(r for r in sim.first_rows if r.get("kind") == "roll_round")["shown"]
    if len(shown) != count or any(not 1 <= int(x["value"]) <= sides for x in shown):
        raise AssertionError(f"the first roll_round did not show four d{sides}: {shown}")
    for nid, node in enumerate(graph.nodes):
        if node.get("e"):
            continue
        if sum(node["o"]) > count or sum(node["p"]) > sum(node["o"]) or any(p > o for p, o in zip(node["p"], node["o"])):
            raise AssertionError(f"position {nid}: pool {node['p']} of {node['o']} is not four d{sides}")
    return {"count": count, "sides": sides, "dice": sheet}


def engine_knife(scenario):
    """When the skiffman's knife is on offer, as the engine says it (`phase()["knife"]`, `knife_state()`).

    The scenario's `knife.revealed_by` names the talk whose reply brings the knife up. Until that reply has been
    given the engine refuses both routes (`KnifeNotMentionedError`) and reports them closed; after it, the ask is
    open and the force waits for a refusal (D-034). The page hides the two rows until the reply, and the topic it
    waits for is this one, not one the page chose.
    """
    sim = new_sim(scenario)
    eng = sim.engine
    state = eng.knife_state("pc")
    if not state["needs_mention"]:
        return {"needs": "", "opts": ["knife", "force"]}
    topic = state["mention_topic"]
    if topic != "ask":
        raise AssertionError(f"the knife is now brought up by {topic!r}, not by questioning the skiffman")
    shut = eng.phase("pc")["knife"]
    if not shut["present"] or shut["mentioned"] or shut["ask"]["allowed"] or shut["force"]["allowed"]:
        raise AssertionError(f"the knife is not shut before the question: {shut}")
    for ability in ("Insight", "Brawn"):
        trial = sim.clone()
        try:
            trial.run([10], lambda: trial.engine.talk("pc", "knife", ability))
        except KnifeNotMentionedError:
            continue
        raise AssertionError(f"{ability}: the engine let the knife be asked for before the question")
    out, _rows = sim.run([], lambda: eng.talk("pc", "ask"))
    if not (out.get("knife_mentioned") and out.get("knife_revealed") and "knife" in str(out.get("knife_mention", "")).lower()):
        raise AssertionError(f"the reply to the question no longer brings the knife up: {out}")
    if out["knife_mention"] != scenario.npcs["the-captain"].data["lines"]["ask"]:
        raise AssertionError("the reply the page shows is not the one the engine marked as the mention")
    after = eng.phase("pc")["knife"]
    if not (after["mentioned"] and after["ask"]["allowed"]) or after["force"]["allowed"]:
        raise AssertionError(f"after the question the ask should be open and the force still shut: {after}")
    again, _rows = sim.run([], lambda: eng.talk("pc", "ask"))
    if again.get("knife_revealed"):
        raise AssertionError("the mention is revealed a second time")
    return {"needs": topic, "opts": ["knife", "force"]}


def engine_choice(scenario):
    """The Townsman's attack choice exactly as the engine logs it, for both scripted swings.

    Nothing here is derived by the site: the pending blow carries `attack_choice` (die, sides, face,
    row, range, attack id/name, damage, roll id), and the roll log holds the 1d6 it came from with
    the purpose "<foe> chooses an attack". The page's attack table is checked against both.
    """
    from dmcore import attacks as attacks_mod

    sim = new_sim(scenario)
    for _ in range(4):
        act(sim, "end")
    rule = sim.foe.data["attack_choice"]
    keys = ("die", "sides", "face", "row", "range", "attack_id", "attack_name", "damage", "roll_id")
    picks, seen = [], set()
    for swing in range(2):
        act(sim, "end")
        pending = sim.pending()
        pick = pending.get("attack_choice")
        if not pick or any(k not in pick for k in keys):
            raise AssertionError(f"the pending blow has no engine attack_choice: {pick}")
        for k in ("attack_id", "attack_name", "damage"):
            if pending.get(k if k != "damage" else "damage") in (None, ""):
                raise AssertionError(f"the pending blow lacks {k}")
        entry = next((r for r in sim.campaign.roll_log if r.id == pick["roll_id"]), None)
        if entry is None:
            raise AssertionError("the attack choice is not in the roll log")
        want = f"{sim.foe.name.replace('enemy-', '')} chooses an attack"
        if (entry.formula, entry.purpose, list(entry.dice), entry.outcome) != (
                "1d6", want, [pick["face"]], pick["attack_name"]):
            raise AssertionError(f"roll log entry {entry} does not match the engine's attack_choice {pick}")
        row = rule["table"][pick["row"]]
        lo, hi = attacks_mod.parse_range(row["range"])
        attack = attacks_mod.attack_by_id(sim.foe.data, row["attack"])
        if not (lo <= pick["face"] <= hi) or [lo, hi] != list(pick["range"]) or row["attack"] != pick["attack_id"] \
                or str(attack["name"]) != pick["attack_name"] or str(attack["damage"]) != str(pick["damage"]) \
                or pick["sides"] != 6 or pick["die"] != "d6":
            raise AssertionError(f"attack_choice {pick} disagrees with the Townsman's table")
        if pending["attack_id"] != pick["attack_id"] or pending["attack_name"] != pick["attack_name"]:
            raise AssertionError("the pending blow's attack differs from its attack_choice")
        picks.append({k: pick[k] for k in keys if k != "roll_id"})
        act(sim, "blow")
        seen.add(pick["attack_id"])
    if len(seen) != 2:
        raise AssertionError("the script no longer plays both of the Townsman's attacks")
    return {"formula": entry.formula, "purpose": entry.purpose, "picks": picks}


def foe_card(foe):
    """The Townsman as the engine holds him: the stats and the attack table the card prints."""
    from dmcore import attacks as attacks_mod

    data = foe.data
    rule = data.get("attack_choice") or {}
    sides = attacks_mod.choice_sides(data)
    if not sides or not data.get("attacks"):
        raise AssertionError("the Red Townsman no longer carries the two-attack table")
    table = []
    for row in rule["table"]:
        attack = attacks_mod.attack_by_id(data, row["attack"])
        lo, hi = attacks_mod.parse_range(row.get("range"))
        table.append({"range": [lo, hi], "name": str(attack["name"]), "damage": str(attack["damage"])})
    return {"name": foe.name.replace("enemy-", ""), "tier": str(data.get("tier") or ""), "hp": int(data["max_hp"]),
            "ac": int(data["ac"]), "hit": int(data.get("to_hit", 0) or 0),
            "resist": {k: int(v) for k, v in (data.get("resist") or {}).items()},
            "die": attacks_mod.die_label(sides), "attacks": table, "journal": str(data.get("journal") or "")}


def build(scenario, check=True):
    """The whole run, as the page loads it."""
    graph = Graph(scenario).run()
    if not any(ENTRANCE_TEXT in (rec.get("cl") or []) for rec in graph.recs):
        raise AssertionError("the Townsman's entrance line is not the one the page re-tells any more")
    lock = engine_lock(scenario)
    check_phases(graph, lock)
    # The engine's reason when no second counter is on offer: the tooltip and the accessible description, never printed.
    spent = {graph.phases[i]["reaction"]["reason"] for i, n in enumerate(graph.nodes) if n.get("x")}
    if len(spent) != 1:
        raise AssertionError(f"the engine gives {len(spent)} different reasons for a spent counter: {spent}")
    lock["spent"] = spent.pop()
    # A blow that has landed (no counter) leaves a round that has none to take back: the next round gives it back.
    if not any(n.get("x") for n in graph.nodes):
        raise AssertionError("no position reaches a held counter")
    choice = engine_choice(scenario)
    four = engine_pool(scenario, graph)
    free = free_unlocks(scenario)
    knife = engine_knife(scenario)
    end = death(scenario)
    if check:
        verify(graph, scenario)
    meta = {}
    for oid, spec_ in OPTIONS.items():
        entry = {"t": spec_["t"], "k": spec_["kind"], "v": ENGINE_VERB[oid],
                 "ph": TAG_LETTER[lock["table"][ENGINE_VERB[oid]]]}
        if spec_.get("c"):
            entry["c"] = [int(spec_["c"].get(name, 0)) for name in POOL_ORDER]
        entry.update(META.get(oid, {}))
        meta[oid] = entry
    sim = new_sim(scenario)
    rules = sim.engine._rules()
    objective = next(iter(scenario.raw["objectives"]))
    looks = {key: {k: v for k, v in die_kind(rules, key).items() if k in ("fill", "rim", "ink", "rim_width", "pattern", "label")}
             for key in ("player", "enemy", "omen")}
    # The skiffman is on the Slipway for rolls 1 and 2 and gone on roll 3: the scenario's dock clock casts him off
    # on its third round. The page's "task" line is that clock, nothing more.
    gone = min(node["r"] for node in graph.nodes if "r" in node and "f" not in node and "c" not in node and "v" not in node)
    dock = scenario.locations[scenario.starting_location]
    if not any(e["do"] == "cast_off" and int(e["after_round"]) == gone for e in dock.clock):
        raise AssertionError(f"the skiffman is gone on roll {gone}, but the dock clock does not cast him off then")
    from dmcore.dice import FACE_POINT_BOSS, FACE_POINT_CHECK, FACE_POINT_COMBAT, proficiency_from_dice
    prof = proficiency_from_dice(sim.pc.data["dice"], unlocked=sim.pc.data.get("dice_unlocked"))
    if any(int(prof.get(name, 0)) < 1 for name in POOL_ORDER):
        raise AssertionError(f"Charles's dice no longer show every attribute: {prof}")
    return {
        "hp": MAX_HP, "ac": int(sim.pc.data["ac"]), "san": int(sim.pc.data["sanity"]),
        "foe": foe_card(sim.foe), "def": graph.defence,
        "first": sim.first_clock, "dice": looks,
        "objective": {"name": objective["name"], "text": " ".join(str(objective["description"]).split()),
                      "line": _objective_line(scenario, sim, objective["name"])},
        "gone": gone,
        "prof": {name: int(prof[name]) for name in POOL_ORDER},
        "fist": [str(a) for a in (rules.get("fist_attributes") or ["Brawn", "Finesse"])],
        "facepoints": {"check": FACE_POINT_CHECK, "combat": FACE_POINT_COMBAT, "boss": FACE_POINT_BOSS},
        "pool": list(POOL_ORDER), "opt": meta, "free": free, "death": end, "lock": lock, "choice": choice, "four": four,
        "knife": knife,
        "n": graph.nodes, "rec": graph.recs,
    }
