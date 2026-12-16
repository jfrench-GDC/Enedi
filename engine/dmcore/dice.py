"""Dice: pure, validated, seedable.

A roll is a parsed formula evaluated against an optional seedable RNG, so the
same seed reproduces the same roll. Determinism is what makes combat and
save/resume *testable* — the acceptance tests in ``tests/`` rely on it.
"""
from __future__ import annotations

import random
import re
from dataclasses import dataclass

# d20, 1d20, 3d6, 2d6+3, 1d8-1, 4d6kh3 (keep-highest), 4d6kl2 (keep-lowest)
# The modifier captures its own sign; kh/kl may attach without a leading space.
_DICE_RE = re.compile(
    r"""^
    (?P<count>\d*)d(?P<sides>\d+)
    (?P<mod>[+-]?\d+)?            # optional signed modifier
    (?:\s*kh\s*(?P<kh>\d+))?      # keep highest N
    (?:\s*kl\s*(?P<kl>\d+))?      # keep lowest N
    \s*$
    """,
    re.IGNORECASE | re.VERBOSE,
)


class DiceError(ValueError):
    """Raised for a malformed or impossible dice formula."""


@dataclass(frozen=True)
class Roll:
    """The outcome of a roll: the dice faces, any modifier, and the total."""

    formula: str
    dice: tuple[int, ...]
    modifier: int = 0
    kept: tuple[int, ...] = ()  # the dice that counted (after kh/kl), if any

    @property
    def natural(self) -> int:
        """Sum of the dice that counted (excludes the modifier)."""
        return sum(self.kept or self.dice)

    @property
    def total(self) -> int:
        return self.natural + self.modifier

    def to_dict(self) -> dict:
        return {
            "formula": self.formula,
            "dice": list(self.dice),
            "modifier": self.modifier,
            "kept": list(self.kept),
            "natural": self.natural,
            "total": self.total,
        }


def parse_formula(formula: str) -> dict:
    """Parse ``formula`` into its components. Raises :class:`DiceError` if malformed."""
    m = _DICE_RE.match(formula or "")
    if not m:
        raise DiceError(f"Malformed dice formula: {formula!r}")
    d = m.groupdict()
    count = int(d["count"]) if d["count"] else 1
    sides = int(d["sides"])
    mod = int(d["mod"]) if d["mod"] is not None else 0
    kh = int(d["kh"]) if d["kh"] is not None else 0
    kl = int(d["kl"]) if d["kl"] is not None else 0
    if sides < 1:
        raise DiceError("Dice must have at least 1 side")
    if count < 1:
        raise DiceError("Must roll at least 1 die")
    if kh and kl:
        raise DiceError("Specify only one of kh (keep-highest) or kl (keep-lowest)")
    if kh and kh > count:
        raise DiceError(f"kh {kh} exceeds the number of dice ({count})")
    if kl and kl > count:
        raise DiceError(f"kl {kl} exceeds the number of dice ({count})")
    return {"count": count, "sides": sides, "mod": mod, "kh": kh, "kl": kl}


def roll_formula(formula: str, rng: "random.Random | None" = None) -> Roll:
    """Roll ``formula``. Pass a seeded ``random.Random`` for reproducible results."""
    if rng is None:
        rng = random.Random()
    spec = parse_formula(formula)
    faces = tuple(rng.randint(1, spec["sides"]) for _ in range(spec["count"]))
    kept = faces
    if spec["kh"]:
        kept = tuple(sorted(faces, reverse=True)[: spec["kh"]])
    elif spec["kl"]:
        kept = tuple(sorted(faces)[: spec["kl"]])
    return Roll(formula=formula, dice=faces, modifier=spec["mod"], kept=kept)


class Roller:
    """A named, optionally-seeded RNG so a whole session can be replayed."""

    def __init__(self, seed: "int | None" = None) -> None:
        self.seed = seed
        self._rng = random.Random(seed)
        self._history: list[Roll] = []

    def roll(self, formula: str) -> Roll:
        r = roll_formula(formula, self._rng)
        self._history.append(r)
        return r

    def capture(self) -> dict:
        """The seed and generator state, so a reloaded campaign continues this stream."""
        version, state, gauss = self._rng.getstate()
        return {"seed": self.seed, "version": version, "state": list(state), "gauss": gauss}

    def restore(self, saved: dict) -> None:
        state = saved.get("state")
        if not isinstance(state, list):
            return
        self._rng.setstate((int(saved.get("version") or 3), tuple(state), saved.get("gauss")))

    @property
    def history(self) -> list[Roll]:
        return list(self._history)


def roller_from_campaign(campaign) -> Roller:
    """Continue a saved stream. A campaign with only a seed starts that stream over."""
    saved = getattr(campaign, "roller_state", None)
    seed = None
    if isinstance(saved, dict) and isinstance(saved.get("seed"), int) and not isinstance(saved.get("seed"), bool):
        seed = saved["seed"]
    elif isinstance(getattr(campaign, "seed", None), int) and not isinstance(campaign.seed, bool):
        seed = campaign.seed
    roller = Roller(seed=seed)
    if isinstance(saved, dict):
        roller.restore(saved)
    return roller


# --------------------------------------------------------------------------- #
# Dicebound ruleset: a die whose faces are *attributes* with point values
# --------------------------------------------------------------------------- #
# The per-face cap: no single face may carry more than this many attribute-points,
# combined or not (decision D-013). A blank face is 0.
# Level 1 spends POINT_BUDGET points across both dice; those face totals *are*
# the four stats (D-016). Die.validate still checks only the per-face cap so a
# die can be inspected on its own; the budget is checked when a character is forged.
FACE_CAP = 1
POINT_BUDGET = 10
DIE_SIDES = 4
# Progression: unspent face-points earned in play (combat / passed gates).
FACE_POINT_COMBAT = 1
FACE_POINT_BOSS = 2
FACE_POINT_CHECK = 1
QUILP_SEED_POINTS = 3
STARTING_DICE = 4
MAX_DICE = 5  # book die_count plus one Quilp bargain die
# Die-face attributes. Sanity is a mind-health track, not a face (D-016).
# Insight is the current fourth face; older books used Resolve for the same slot.
ATTRIBUTES = ("Brawn", "Finesse", "Vision", "Insight")
_ATTRIBUTE_ALIASES = {"Resolve": "Insight", "resolve": "Insight"}


def face_points(face) -> int:
    """Total attribute-points on a single die face.

    A face is a mapping of attribute -> points (e.g. ``{"Brawn": 3}``, or a *combined*
    face ``{"Brawn": 2, "Finesse": 1}``), or a scalar / empty for a *blank* face, which
    counts as 0. A combined face counts its parts together; the per-face cap (3) is
    enforced by the scenario validator, not here, so this stays a pure measurement.
    """
    if isinstance(face, dict):
        return sum(int(v) for v in face.values())
    return 0


# Tokens that mean "a blank face" (0 points). A blank face is a die side that does
# nothing — it exists so a die can have sides that cost nothing to show.
_BLANK = (None, False, 0, "blank", {})


def attribute_points(dice) -> dict:
    """Sum face-points per attribute across a character's dice.

    ``dice`` may be :class:`Die` objects or ``{faces: [...]}`` dicts. Unknown
    attributes are kept so a bad build is visible; creation rejects them.
    """
    totals = {a: 0 for a in ATTRIBUTES}
    for die in dice or []:
        faces = die.faces if hasattr(die, "faces") else (die.get("faces") or [])
        for face in faces:
            for attr, pts in normalise_face(face).items():
                totals[str(attr)] = totals.get(str(attr), 0) + int(pts)
    return totals


def proficiency_from_dice(dice, *, cap: int | None = None, divisor: int | None = None,
                          unlocked=None) -> dict:
    """Proficiency is how many unlocked faces show each attribute.

    One face counts once, even when its pip is 2. A blank face adds nothing.
    A locked die (index at or past ``unlocked``) does not count. ``cap`` and
    ``divisor`` are ignored; they remain so older call sites still load.
    """
    del cap, divisor
    rows = list(dice or [])
    if unlocked is None:
        limit = len(rows)
    else:
        try:
            limit = max(0, int(unlocked))
        except (TypeError, ValueError):
            limit = len(rows)
    totals: dict[str, int] = {}
    for die in rows[:limit]:
        faces = die.faces if hasattr(die, "faces") else ((die or {}).get("faces") or [])
        for face in faces:
            shown = {
                str(attr) for attr, pts in normalise_face(face).items()
                if int(pts or 0) > 0
            }
            for attr in shown:
                totals[attr] = totals.get(attr, 0) + 1
    return {attr: n for attr, n in totals.items() if n}


def _rule_int(rules: dict | None, key: str, default: int) -> int:
    if not isinstance(rules, dict) or rules.get(key) is None:
        return int(default)
    try:
        return int(rules.get(key))
    except (TypeError, ValueError):
        return int(default)


def dice_shape(rules: dict | None = None) -> tuple[int, int, int, int]:
    """``(die_count, die_sides, face_cap, point_budget)`` from a rules profile."""
    return (
        max(1, _rule_int(rules, "die_count", STARTING_DICE)),
        max(1, _rule_int(rules, "die_sides", DIE_SIDES)),
        max(1, _rule_int(rules, "face_cap", FACE_CAP)),
        max(0, _rule_int(rules, "point_budget", POINT_BUDGET)),
    )


def allowed_attributes(rules: dict | None = None) -> tuple[str, ...]:
    """Attribute names a forge may put on a face."""
    if isinstance(rules, dict):
        tuned = rules.get("attributes")
        if isinstance(tuned, (list, tuple)) and tuned:
            return tuple(str(a) for a in tuned if str(a).strip())
    return ATTRIBUTES


def canonical_attribute(name, rules: dict | None = None) -> str:
    """Map a face/check attribute onto the live book (Resolve → Insight)."""
    text = str(name or "").strip()
    if not text:
        return text
    attrs = allowed_attributes(rules)
    if text in attrs:
        return text
    titled = text[:1].upper() + text[1:]
    if titled in attrs:
        return titled
    alias = _ATTRIBUTE_ALIASES.get(text) or _ATTRIBUTE_ALIASES.get(titled)
    if alias and alias in attrs:
        return alias
    return titled


_DIE_NAMES = ("iron", "glass", "bone", "ash", "ember", "slate", "oak", "steel")


def conform_dice(dice_spec, rules: dict | None = None) -> list[dict]:
    """Resize authored or forged dice to the ruleset's die count and sides.

    Extra faces are dropped (first faces kept). Missing faces become blanks.
    Extra dice are dropped; missing dice are added as blank dice. Point totals
    may change when faces are truncated — that is intentional when the book
    shrinks the die.
    """
    count, sides, _cap, _budget = dice_shape(rules)
    src = list(dice_spec or [])
    out: list[dict] = []
    for i in range(count):
        if i < len(src):
            raw = src[i]
            if hasattr(raw, "to_dict"):
                die = raw.to_dict()
            elif isinstance(raw, dict):
                die = dict(raw)
            else:
                die = {"id": _DIE_NAMES[i % len(_DIE_NAMES)], "faces": []}
            faces = list(die.get("faces") or [])
            die_id = str(die.get("id") or _DIE_NAMES[i % len(_DIE_NAMES)])
        else:
            faces = []
            die_id = _DIE_NAMES[i % len(_DIE_NAMES)] if i < len(_DIE_NAMES) else f"die{i + 1}"
        if len(faces) > sides:
            faces = faces[:sides]
        while len(faces) < sides:
            faces.append({})
        out.append({"id": die_id, "faces": faces})
    return out


def validate_character_dice(dice_spec, rules: dict | None = None) -> list[str]:
    """Issues with a level-1 forge. Empty means the dice may be stored.

    Die count, sides, face cap, point budget, and attributes come from the
    ruleset profile when provided; otherwise the module defaults (four dice,
    four faces, face_cap 1, budget 10, Brawn/Finesse/Vision/Insight).
    """
    count, sides, cap, budget = dice_shape(rules)
    attrs = allowed_attributes(rules)
    issues: list[str] = []
    spec = list(dice_spec or [])
    if len(spec) != count:
        issues.append(
            f"a level-1 character has exactly {count} dice"
            if count != 1 else "a level-1 character has exactly one die"
        )
    total = 0
    for i, die in enumerate(spec):
        if not isinstance(die, dict):
            issues.append(f"die {i + 1} is not a mapping")
            continue
        faces = die.get("faces") or []
        if len(faces) != sides:
            issues.append(f"die {i + 1} must have {sides} faces")
        for j, face in enumerate(faces):
            norm = normalise_face(face)
            pts = sum(int(v) for v in norm.values())
            total += pts
            if pts > cap:
                issues.append(
                    f"die {i + 1} face {j + 1} has {pts} points, over the cap of {cap}"
                )
            for attr, val in norm.items():
                if attr not in attrs:
                    issues.append(f"die {i + 1} face {j + 1} uses unknown attribute {attr!r}")
                if int(val) < 0:
                    issues.append(f"die {i + 1} face {j + 1} gives negative points")
    if len(spec) == count and total != budget:
        issues.append(f"face points must total {budget}, not {total}")
    return issues


def normalise_face(face) -> dict:
    """Coerce any face token into a ``{attribute: points}`` mapping.

    A blank face (None / 0 / "blank" / {} ) becomes ``{}``. A bare number is treated
    as a blank (it names no attribute). A mapping is normalised to int point values.
    """
    if face in _BLANK or (isinstance(face, str) and face.strip().lower() in {"blank", ""}):
        return {}
    if isinstance(face, dict):
        return {str(k): int(v) for k, v in face.items()}
    # a bare int/float names no attribute -> blank
    return {}


@dataclass
class Die:
    """A *customizable* die: a stable, ordered set of faces, each an attribute-pool.

    A face is a mapping ``{attribute: points}`` (e.g. ``{"Brawn": 3}``) or a *blank*
    face (``{}``, worth 0 points). A face may *combine* attributes, but a single face
    may not exceed :data:`FACE_CAP` points.

    The faces are a **stable character property**: the engine re-rolls which face
    *shows* each round, but the faces themselves are fixed between rounds — you
    customise a die at character creation and on a level-up, never mid-round. That is
    why :meth:`roll_face` (an outcome) and the die's ``faces`` (its definition) are
    distinct: one changes every round, the other does not.
    """
    id: str
    faces: tuple = ()

    def __post_init__(self) -> None:
        self.faces = tuple(normalise_face(f) for f in self.faces)

    @property
    def sides(self) -> int:
        """How many faces the die has (its 'sides')."""
        return len(self.faces)

    @property
    def total_points(self) -> int:
        """Attribute-points spread across all faces (informational; not capped)."""
        return sum(face_points(f) for f in self.faces)

    def roll_face(self, value: int) -> dict:
        """Return the face that shows for a raw die value (1..sides).

        Values wrap with modulo so an out-of-range fallback (e.g. the FakeRoller's
        default 10 on a 6-face die) still lands on a real face.
        """
        if not self.faces:
            return {}
        return self.faces[(value - 1) % len(self.faces)]

    def validate(self, *, face_cap: int | None = None) -> list[str]:
        """Per-face-cap and non-negativity issues. Empty means the die is legal."""
        cap = FACE_CAP if face_cap is None else max(1, int(face_cap))
        issues: list[str] = []
        if not self.faces:
            issues.append(f"die {self.id!r} has no faces")
        for i, f in enumerate(self.faces):
            pts = face_points(f)
            if pts > cap:
                issues.append(
                    f"die {self.id!r} face {i} ({f}) has {pts} points, "
                    f"over the per-face cap of {cap}"
                )
            for attr, v in f.items():
                if v < 0:
                    issues.append(f"die {self.id!r} face {i} gives negative points to {attr!r}")
        return issues

    def to_dict(self) -> dict:
        return {"id": self.id, "faces": [dict(f) for f in self.faces]}

    @classmethod
    def from_dict(cls, d: dict) -> "Die":
        return cls(id=d.get("id", "die"), faces=d.get("faces", []))
