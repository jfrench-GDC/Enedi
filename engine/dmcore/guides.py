"""Play and run help for every ruleset family.

These chapters tell a player how to sit at this table and a keeper how to run
the family's procedures as this project implements them. They are table practice
and desk support — not copyrighted rulebook prose.
"""
from __future__ import annotations

from typing import Any


def _rule(entry_id: str, title: str, text: str) -> dict[str, Any]:
    return {
        "id": entry_id,
        "kind": "rule",
        "title": title,
        "text": text,
        "runs": False,
    }


def _desk_play() -> list[dict[str, Any]]:
    return [
        _rule(
            "play-desk",
            "At this table",
            "Speak what your character tries. The story answers in the log. "
            "When the fiction needs a procedure, use Act / the play rail: pick the "
            "attempt the desk offers, confirm targets if asked, and read the outcome "
            "the engine returns. You never invent the numbers — the table rolls them.",
        ),
        _rule(
            "play-rail",
            "The five panels",
            "Play holds the scene, what you can see, actions, and dice. You is your "
            "sheet. Pack is carried gear and load. Journal is aims, places, evidence, "
            "enemies, gear notes, and this Help. Hands (when the ruleset uses them) "
            "holds fate points, willpower, or the round's pool. Labels follow the "
            "active ruleset.",
        ),
        _rule(
            "play-sheet",
            "Your sheet",
            "Keep ratings, tracks, conditions, and notes honest. The editor's "
            "character page and the You panel show the same fields the engine reads. "
            "If a number is not on the sheet, the table cannot spend or test it.",
        ),
        _rule(
            "play-when",
            "When to roll",
            "Say the attempt in plain language first. Roll only when the outcome is "
            "uncertain and interesting. On a clear success or failure with no stake, "
            "the keeper narrates and you move on. Pushes, spends, and second chances "
            "only apply when this family's procedures name them.",
        ),
    ]


def _desk_run() -> list[dict[str, Any]]:
    return [
        _rule(
            "run-prep",
            "Preparing a scenario",
            "Author rooms, ways, facts, objectives, and a party whose sheet matches "
            "the ruleset. Validate before play. Every PC needs the ratings this "
            "family's engine reads (skills, actions, abilities, ranks, and so on). "
            "Start the party in a real location with at least one open aim.",
        ),
        _rule(
            "run-session",
            "Running the session",
            "Describe the place and who is present. Ask what they do. When a "
            "procedure applies, call for the matching check or spend on the desk — "
            "do not hand-wave numbers the engine owns. Advance rooms and aims when "
            "the fiction moves; keep Journal entries when clues or gear matter later.",
        ),
        _rule(
            "run-checks",
            "Calling for checks",
            "Name the ability or skill, the difficulty or opposition the family "
            "uses, and what success, partial, and failure change in the fiction. "
            "Prefer one clear stake. Stack only the modifiers this engine applies "
            "(bonus/penalty dice, difficulty steps, assists) — leave the rest in prose.",
        ),
        _rule(
            "run-outcomes",
            "Reading outcomes",
            "Apply the engine's result, then narrate. Tracks (HP, Sanity, stress, "
            "fate consequences) change only through the procedures wired for this "
            "ruleset. Soften fiction around a hard number; do not rewrite the number.",
        ),
        _rule(
            "run-author",
            "Authoring tips",
            "Write encounters the sheet can actually meet. Put clues where "
            "investigative spends or Look actions can find them. Leave empty space "
            "for failure that still moves the story. Use the rules editor's book "
            "for written procedures; use this Help for how to play and run them here.",
        ),
    ]


def _entries(*parts: list[dict[str, Any]]) -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    seen: set[str] = set()
    for part in parts:
        for entry in part:
            if entry["id"] in seen:
                continue
            seen.add(entry["id"])
            out.append(entry)
    return out


def _family(
    play_extra: list[dict[str, Any]],
    run_extra: list[dict[str, Any]],
) -> dict[str, list[dict[str, Any]]]:
    return {
        "play": _entries(_desk_play(), play_extra),
        "run": _entries(_desk_run(), run_extra),
    }


GUIDES: dict[str, dict[str, list[dict[str, Any]]]] = {
    "dicebound": _family(
        [
            _rule(
                "play-pool",
                "The round's pool",
                "Each round, roll your dice. The faces that show are the pool. "
                "A play spends points of its attribute from that pool; spent points "
                "are gone whether the check succeeds or fails. Commit extra points "
                "(up to three) to raise the d20 check after the spend.",
            ),
            _rule(
                "play-check",
                "The check",
                "When a play calls for a check, roll d20 + proficiency against the "
                "play's base, the room, and the target's resistance. Meet the number "
                "to land the effect; fall short by the play's margin for a partial; "
                "lower is a fail. A natural 20 (or a total of 20) is critical.",
            ),
            _rule(
                "play-omens",
                "Wounds and omens",
                "Losing hit points or Sanity can draw an omen table. Omens may pin "
                "ailments to a die face, the d20, a hand, or the room. Cure costs are "
                "spent from the pool when the fiction allows — they are not free.",
            ),
            _rule(
                "play-react",
                "Reactions",
                "Defence reactions spend pool to raise defence when something swings "
                "back. Ready them on the scenario rules page; fire them from the play "
                "rail when the table offers the reaction.",
            ),
        ],
        [
            _rule(
                "run-rooms",
                "Rooms and resistance",
                "Set room difficulty and enemy resistance so spends matter. Light, "
                "fog, and environment change Vision and Look. Put plays on cards the "
                "party can afford with their dice faces.",
            ),
            _rule(
                "run-swing",
                "Swing-back",
                "After a failed or partial attempt against a threat, let the table "
                "offer swing-back and reactions. Do not invent a second damage lane "
                "outside the engine's attack and omen path.",
            ),
        ],
    ),
    "brp": _family(
        [
            _rule(
                "play-percentile",
                "Percentile checks",
                "Roll d100 under or equal to the skill (or characteristic×5 when "
                "the table asks for a characteristic). Hard and extreme bands sit "
                "at half and one-fifth of the rating. Bonus and penalty dice replace "
                "the tens die; they do not stack past what the desk applies.",
            ),
            _rule(
                "play-push",
                "Pushing a roll",
                "When the keeper allows a push, attempt the same skill again with a "
                "clearly worse consequence on failure. You cannot push a combat "
                "attack or a Luck roll. Mark the push on the sheet's fiction, not as "
                "a free reroll.",
            ),
            _rule(
                "play-sanity",
                "Sanity and combat",
                "Sanity loss can force temporary or indefinite madness tracks the "
                "scenario defines. In a fight, Dodge, Fighting, and firearms use the "
                "same percentile read. Damage subtracts hit points; major wounds and "
                "unconsciousness follow the engine's wound rules when wired.",
            ),
            _rule(
                "play-coc-sheet",
                "Investigator sheet",
                "Call of Cthulhu investigators carry characteristics, half/fifth "
                "derived values, a full skill list, weapons, background, gear, and "
                "Sanity/HP/Luck/MP. Fill every block the editor shows — empty skills "
                "roll at the base the scenario set, not at inventiveness.",
            ),
        ],
        [
            _rule(
                "run-clues",
                "Clues and difficulty",
                "Put investigative facts behind skills the party has. Call Hard or "
                "Extreme only when the fiction is truly resistant. Prefer letting a "
                "success find the clue and a failure cost time or Sanity, not a dead "
                "stop with no other path.",
            ),
            _rule(
                "run-mythos",
                "Mythos pressure",
                "Sanity checks belong to moments that show the unnatural. State the "
                "loss range before the roll when the scenario names it. Keep chase "
                "and combat stakes visible so players know when to Dodge, fight, or flee.",
            ),
        ],
    ),
    "ember": _family(
        [
            _rule(
                "play-d20",
                "Ability checks",
                "Roll d20 + the relevant ability modifier against a difficulty "
                "class. Meet or beat the DC to succeed. Advantage and disadvantage "
                "(when the table grants them) roll twice and keep high or low.",
            ),
            _rule(
                "play-fight",
                "Simple fights",
                "Attacks are d20 + attack bonus versus armour class. Damage is the "
                "weapon's dice. Hit points hit zero mean the character is down until "
                "the fiction or a recovery rule says otherwise.",
            ),
        ],
        [
            _rule(
                "run-dc",
                "Setting DCs",
                "Use easy / medium / hard bands the book names. Say the ability "
                "before the roll. Keep Ember-Lite lean: one check, one stake, move on.",
            ),
        ],
    ),
    "ore": _family(
        [
            _rule(
                "play-sets",
                "Reading sets",
                "Roll a pool of d10s. Matching height (face) and width (count) form "
                "sets. Wider beats taller when the table compares; height often picks "
                "hit location. Declare what you are trying before you roll.",
            ),
            _rule(
                "play-strike",
                "Striking",
                "An attack set's width is damage and its height is location when "
                "locations are in play. Gobble dice and area tricks only apply when "
                "the scenario or sheet gives them.",
            ),
        ],
        [
            _rule(
                "run-pool",
                "Building pools",
                "Stat + skill (or the book's equivalent) sets the dice count. Difficulty "
                "removes dice or raises the set needed — use the same method for the "
                "whole session. Enemies need clear widths so players can read the threat.",
            ),
        ],
    ),
    "fitd": _family(
        [
            _rule(
                "play-action",
                "Action rolls",
                "Pick an action rating. Roll that many d6 and keep the highest. "
                "6 is a full success, 4–5 is success with a consequence, 1–3 fails "
                "with a consequence. Position (controlled / risky / desperate) and "
                "effect (limited / standard / great) frame what follows.",
            ),
            _rule(
                "play-stress",
                "Stress, harm, and resists",
                "Stress absorbs consequences; pushing yourself can add a die at a "
                "stress cost. Resist rolls cut a consequence's severity for stress. "
                "Harm levels stack toward needing help or being taken out. Mark "
                "trauma when stress overflows the track.",
            ),
            _rule(
                "play-group",
                "Teamwork",
                "Set-up, assist, and group actions share dice and stress as the "
                "desk offers them. Clocks track long threats and scores — tick them "
                "when the fiction earns a segment, not as decoration.",
            ),
        ],
        [
            _rule(
                "run-position",
                "Position and effect",
                "State position and effect before the roll. A desperate / limited "
                "frame should feel costly; controlled / great should feel earned. "
                "Fill clocks in the open so the crew can see pressure rising.",
            ),
            _rule(
                "run-score",
                "Scores and downtime",
                "Frame a clear score goal, engagement risk, and downtime obligations. "
                "Between scores, spend downtime on recovery, projects, and vice — "
                "even if some bookkeeping stays on paper outside the engine.",
            ),
        ],
    ),
    "gumshoe": _family(
        [
            _rule(
                "play-invest",
                "Investigative spends",
                "Investigative abilities find clues. A zero spend always gets the "
                "core clue when you are in the right place and use the right ability. "
                "Spend points from the pool for extra benefit the keeper offers.",
            ),
            _rule(
                "play-general",
                "General tests",
                "General abilities spend from their pools against a difficulty. "
                "You may spend after seeing the difficulty when the table allows. "
                "Refresh patterns follow the scenario's pacing (scenes, sessions).",
            ),
        ],
        [
            _rule(
                "run-clue",
                "Core clues",
                "Every necessary clue must be reachable with an investigative "
                "ability without a failed gate. Hide optional colour behind spends. "
                "General tests cover chases, fights, and infiltration — price them "
                "so pools matter across the mystery.",
            ),
        ],
    ),
    "osr": _family(
        [
            _rule(
                "play-save",
                "Checks and saves",
                "Roll high on a d20 against a target number, or use the save the "
                "sheet lists. Exploration cares about light, turns, rations, and "
                "encumbrance as much as combat maths.",
            ),
            _rule(
                "play-explore",
                "Old-school play",
                "Ask about the room. Map as you go. Fleeing and parley are valid. "
                "Hit points are low; retreat is wisdom. Hirelings and reaction rolls "
                "matter when the table brings them in.",
            ),
        ],
        [
            _rule(
                "run-danger",
                "Dangerous worlds",
                "Telegraph threats. Random encounters burn resources. Treasure and "
                "XP follow the scenario's economy. Do not soft-land every bad roll — "
                "the tension is the point.",
            ),
        ],
    ),
    "tiny": _family(
        [
            _rule(
                "play-tiny",
                "Rolling dice",
                "Test with 2d6 (or 1d6 / 3d6 with Disadvantage / Advantage). A "
                "5+ on any die succeeds. Traits, weapons, and heritage modify when "
                "the sheet says they do — declare them before the roll.",
            ),
            _rule(
                "play-hp",
                "Hit points",
                "Damage drops HP. At zero you are dying or out per the table's "
                "reading of the engine. Focus on fiction-first: one clear test beats "
                "a pile of micro-rolls.",
            ),
        ],
        [
            _rule(
                "run-tiny",
                "Keeping it tiny",
                "One trait, one test, one consequence. Enemies are a few HP and a "
                "threat tag. Save detailed inventories for items that change a test.",
            ),
        ],
    ),
    "icrpg": _family(
        [
            _rule(
                "play-target",
                "Target numbers",
                "Roll d20 + stat + gear versus the room's target (or the effort "
                "track). Beating the target does the thing; effort can chip a larger "
                "job across turns.",
            ),
            _rule(
                "play-hearts",
                "Hearts and loot",
                "Hearts are chunks of HP. Loot forms matter when tagged on gear. "
                "Timers and far-near-close distance keep scenes moving on index-card "
                "pacing.",
            ),
        ],
        [
            _rule(
                "run-targets",
                "Room targets",
                "Set a single target number per room or challenge. Raise it for "
                "harder beats. Put effort on big doors, rituals, and bosses so the "
                "party can see progress.",
            ),
        ],
    ),
    "gurps": _family(
        [
            _rule(
                "play-3d6",
                "Success rolls",
                "Roll 3d6 under or equal to skill or attribute. Margin of success "
                "or failure matters for degree. Criticals land on the usual 3–4 / "
                "17–18 bands the engine uses. Contests compare margins.",
            ),
            _rule(
                "play-active",
                "Active defence",
                "After a hit is rolled, defend with Dodge, Parry, or Block when the "
                "desk offers it. Damage, DR, and injury follow the attack result — "
                "do not skip defence to speed fiction unless everyone agrees.",
            ),
        ],
        [
            _rule(
                "run-mods",
                "Modifiers",
                "Keep situational modifiers short and named (±1 to ±4 typical). "
                "Long modifier shopping stalls play. Prefer one contest over many "
                "trivial rolls.",
            ),
        ],
    ),
    "d20": _family(
        [
            _rule(
                "play-d20sys",
                "The d20 loop",
                "d20 + modifiers versus DC or AC. Skills, attacks, and saves share "
                "that loop. Confirm criticals when the engine asks. Spells and daily "
                "resources spend as the sheet tracks them.",
            ),
            _rule(
                "play-actions",
                "Actions in a round",
                "Take the action economy the profile uses (standard / move / free, "
                "or the edition's equivalent). Attacks of opportunity fire when the "
                "fiction and engine both say so.",
            ),
        ],
        [
            _rule(
                "run-crs",
                "Building opposition",
                "Match CR / challenge to party level loosely; telegraph save DCs. "
                "Terrain and action denial matter more than raw damage spikes.",
            ),
        ],
    ),
    "fourth": _family(
        [
            _rule(
                "play-4e",
                "Powers and roles",
                "At-will, encounter, and daily powers are your menu. Pick a power, "
                "pay its action cost, roll the attack the power names, and apply "
                "hit / miss text the engine resolves. Roles (striker, controller, "
                "and kin) guide positioning more than raw stats.",
            ),
            _rule(
                "play-skillchal",
                "Skill challenges",
                "Out-of-combat obstacles may run as a skill challenge: collect "
                "successes before three failures. Say which skills are primary; "
                "creative secondary skills need keeper buy-in.",
            ),
        ],
        [
            _rule(
                "run-4e",
                "Encounter build",
                "Budget monsters by role and XP. Use the grid or zones so shifts, "
                "pushes, and marks mean something. Skill challenges need a visible "
                "success / failure clock.",
            ),
        ],
    ),
    "fifth": _family(
        [
            _rule(
                "play-5e",
                "Checks, saves, attacks",
                "d20 + proficiency and modifiers versus DC or AC. Advantage and "
                "disadvantage replace most situational stacking. Spell slots, "
                "concentration, and conditions follow the sheet and engine tracks.",
            ),
            _rule(
                "play-rest",
                "Rest and resources",
                "Short rests spend hit dice when the table allows. Long rests "
                "restore the wider kit. Do not assume free healing mid-fight.",
            ),
        ],
        [
            _rule(
                "run-5e",
                "Bounded accuracy",
                "Keep DCs in the bounded band. Legendary and lair actions need "
                "telegraphing. Exploration and social scenes deserve checks too — "
                "not only combat.",
            ),
        ],
    ),
    "fate": _family(
        [
            _rule(
                "play-ladder",
                "The ladder and 4dF",
                "Roll 4dF + skill against opposition or a ladder target. Shifts "
                "measure how well you did. Invoke aspects by spending a fate point "
                "(or free invoke) for +2 or a reroll; compel aspects for a point "
                "when trouble fits.",
            ),
            _rule(
                "play-stress",
                "Stress and consequences",
                "Absorb hits on stress boxes or by taking consequences. Taken out "
                "or concede ends the conflict on terms. Create advantage sets up "
                "aspects others can invoke.",
            ),
        ],
        [
            _rule(
                "run-fate",
                "Aspects on the table",
                "Write situation aspects in the open. Price invokes fairly. Concession "
                "should always be offered before taken out when the fiction allows. "
                "Milestones advance skills and stunts between sessions.",
            ),
        ],
    ),
    "quorum": _family(
        [
            _rule(
                "play-pulse",
                "One move per Pulse",
                "Each Pulse you commit exactly one protocol move: propose, challenge, "
                "cite, revise, retrieve, seal, or pass. When every seat has acted, the "
                "Pulse closes — unanswered challenges strike, Drift recounts, ticks fall.",
            ),
            _rule(
                "play-frame",
                "Frame, Ledger, Seal",
                "Propose warrants onto the Frame with Ledger cites or an honest Gap. "
                "Challenge forces the author to cite or revise next Pulse. Seal the "
                "current digest only when every warrant is grounded. All seats must "
                "Seal the same digest to lock before ticks run out — and keep Drift "
                "under the max.",
            ),
            _rule(
                "play-retrieve",
                "Retrieve is the only roll",
                "Spend Attention to Retrieve. Roll d6 (+2 if Scout) against opacity. "
                "Success pulls one cache fact into the Ledger. Everything else is "
                "checkable protocol — no vibe successes.",
            ),
        ],
        [
            _rule(
                "run-quorum",
                "Engine owns win/lose",
                "Seed the Ledger and cache in the scenario. Let the engine mark "
                "objectives when the Frame locks or when Drift/ticks fail the cell. "
                "Do not hand-wave Seals — emit propose / challenge / cite / retrieve / "
                "seal actions. Roles cheapen moves; they are not Fate aspects.",
            ),
        ],
    ),
    "storyteller": _family(
        [
            _rule(
                "play-pool",
                "Dice pools",
                "Build a pool from attribute + ability (and specialty). Roll d10s; "
                "count successes at the difficulty (often 6+). Ones may cancel or "
                "botch per the engine's read. Willpower can add a success or resist "
                "when the desk offers it.",
            ),
            _rule(
                "play-tracks",
                "Blood, willpower, humanity",
                "Spend and track the pools your sheet shows. Degeneration and "
                "hunger (when present) are keeper calls backed by rolls — do not "
                "ignore them for convenience.",
            ),
        ],
        [
            _rule(
                "run-story",
                "Chronicles",
                "Scenes need a clear ask and a difficulty. Social pools deserve as "
                "much respect as claws. Let failure complicate relationships, not "
                "only hit-point tracks.",
            ),
        ],
    ),
    "amber": _family(
        [
            _rule(
                "play-rank",
                "Ranks, not dice",
                "Compare the relevant attribute rank. Higher wins. The lower rank "
                "changes the contest only by shifting which attribute is tested, "
                "getting help, cheating, or leaving — say which tactic you use.",
            ),
            _rule(
                "play-auction",
                "Stories and auctions",
                "Advancement spends happen between stories, often blind. During "
                "play, lean on declared tactics and fiction; there is no roll to "
                "hide behind.",
            ),
        ],
        [
            _rule(
                "run-amber",
                "Keeping contests clear",
                "Name the attribute before the clash. Allow clever footing changes "
                "when the fiction supports them. Powers (Pattern and kin) stay "
                "scenario-facing until wired — narrate limits you agreed at the start.",
            ),
        ],
    ),
    "pool": _family(
        [
            _rule(
                "play-authored-pool",
                "Dice pools",
                "A check names Attribute+Skill (or one rating). The table builds a "
                "pool of dice from those sheet numbers, rolls, and counts faces that "
                "hit. Tune hit face, die size, and hits needed on the Engine page.",
            ),
        ],
        [
            _rule(
                "run-authored-pool",
                "Calling for pool checks",
                "Ask for Attribute+Skill when both matter. Set hits needed for hard "
                "asks. Second chances (push, spend) stay fiction until Price names a "
                "cost the engine can apply.",
            ),
        ],
    ),
    "blank": _family(
        [
            _rule(
                "play-blank",
                "Your procedures",
                "This book starts empty of resolution rules. Write how attempts are "
                "rolled in the rules editor, then follow those pages at the table. "
                "Until then, use Speak for pure fiction and avoid Act checks the "
                "engine cannot resolve.",
            ),
        ],
        [
            _rule(
                "run-blank",
                "Write before you run",
                "Add resolution, reading, and price chapters before inviting "
                "players to rely on Act. Keep this Help updated so players know "
                "what you actually intend to roll.",
            ),
        ],
    ),
}


def for_family(family: str) -> dict[str, list[dict[str, Any]]]:
    """Plain help payload for play/editor clients."""
    key = str(family or "").strip().lower() or "blank"
    pack = GUIDES.get(key) or GUIDES["blank"]
    return {
        "play": [dict(entry) for entry in pack["play"]],
        "run": [dict(entry) for entry in pack["run"]],
    }


def book_chapters(family: str) -> dict[str, list[dict[str, Any]]]:
    """Play/run chapters merged into a family's book template."""
    pack = for_family(family)
    return {
        "play": [dict(entry) for entry in pack["play"]],
        "run": [dict(entry) for entry in pack["run"]],
    }


def has_chapter(family: str, chapter: str) -> bool:
    pack = GUIDES.get(str(family or "").strip().lower()) or GUIDES["blank"]
    return bool(pack.get(chapter))
