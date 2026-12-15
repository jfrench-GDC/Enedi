"""Search a room, from the paper, on the procedure host.

“Spend one Light to search a room. Roll a six-sided die and add Insight.
The GM sets the difficulty. A tie succeeds. On success, take one clue.”

Light and clues are resources. Insight is a stat supplied when the search
starts. The difficulty is not a number in the document: a missing difficulty
waits for an external decision. Timeout ``hold`` keeps that wait, and
continuation ``resume`` binds the answer and goes on. A tie is a total greater
than or equal to the difficulty.
"""

from __future__ import annotations

from .contract import publish
from .procedures import (
    TYPES,
    ProcedureError,
    _declared_domain,
    construct,
    document,
)


RULE = (
    "Spend one Light to search a room. Roll a six-sided die and add Insight. "
    "The GM sets the difficulty. A tie succeeds. On success, take one clue."
)

# Policies this host actually runs. Hold does not invent a difficulty.
_TIMEOUTS = {"hold"}
_CONTINUATIONS = {"resume"}


def search_document(*, light: int = 1) -> dict:
    """The paper rule as a version 1 procedure. Difficulty stays external."""
    search = construct(
        "search",
        "Search a room",
        [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "input.insight"},
                ],
            }},
            {
                "op": "choice",
                "as": "difficulty",
                "type": "number",
                "participant": "gm",
                "visibility": "public",
                "prompt": "The GM sets the difficulty.",
                "external": {
                    "domain": "integer",
                    "audience": "gm",
                    "timeout": "hold",
                    "continuation": "resume",
                },
            },
            {"op": "compare", "as": "margin", "left": {"ref": "total"}, "right": {"ref": "difficulty"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "clue", "amount": {"lit": 1}},
            ]},
            {"op": "set", "name": "clues", "type": "number", "value": {"ref": "resource.clue"}},
            {"op": "commit"},
        ],
        inputs=[{"name": "insight", "type": "number"}],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "clues", "type": "number"},
        ],
        cost=[{"resource": "light", "amount": 1}],
    )
    return document(
        [search],
        revision="paper-109",
        resources=[
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": int(light), "owner": "personal"},
            {"id": "clue", "label": "Clue", "min": 0, "max": 99, "initial": 0, "owner": "personal"},
        ],
        sheet={"stats": ["Insight"]},
    )


def external_waits(document: dict) -> list:
    """Choice steps that wait for an answer from outside the document."""
    found = []

    def walk(steps) -> None:
        if not isinstance(steps, list):
            return
        for step in steps:
            if not isinstance(step, dict):
                continue
            if step.get("op") == "choice" and isinstance(step.get("external"), dict):
                found.append(step)
            for key in ("steps", "then", "else"):
                walk(step.get(key))

    for proc in document.get("procedures") or []:
        if isinstance(proc, dict):
            walk(proc.get("steps"))
    return found


def decision_complete(step: dict) -> bool:
    """Type, allowed results or a domain, audience, timeout, and continuation."""
    if not isinstance(step, dict) or not isinstance(step.get("external"), dict):
        return False
    spec = step["external"]
    if step.get("type") not in TYPES:
        return False
    allowed = spec.get("allowed")
    has_results = (
        isinstance(step.get("options"), list) and bool(step["options"])
    ) or (isinstance(allowed, list) and bool(allowed))
    if not has_results and not _declared_domain(spec.get("domain")):
        return False
    audience = spec.get("audience")
    if not isinstance(audience, str) or not audience.strip():
        return False
    if spec.get("timeout") not in _TIMEOUTS:
        return False
    if spec.get("continuation") not in _CONTINUATIONS:
        return False
    return True


def publish_rule(document: dict, *, mode: str, ruleset_id: str = "paper-search") -> dict:
    """Automated publication stops at an external wait.

    A complete external decision publishes as adjudicated. The plan digest is
    unchanged by that label.
    """
    if mode not in ("automated", "adjudicated"):
        return {"ok": False, "mode": None, "reason": "unknown mode"}
    waits = external_waits(document) if isinstance(document, dict) else []
    if mode == "automated" and waits:
        return {"ok": False, "mode": None, "reason": "external"}
    if mode == "adjudicated" and (not waits or not all(decision_complete(step) for step in waits)):
        return {
            "ok": False,
            "mode": None,
            "reason": "incomplete" if waits else "external",
        }
    try:
        published = publish(document, ruleset_id=ruleset_id)
    except ProcedureError as exc:
        return {
            "ok": False,
            "mode": None,
            "reason": str(exc),
            "diagnostics": list(exc.diagnostics),
        }
    resolved = "adjudicated" if waits else "automated"
    published = dict(published)
    published["ok"] = True
    published["mode"] = resolved
    return published
