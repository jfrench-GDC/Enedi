"""The publication gate.

A ruleset becomes the table's plan only when the compiler accepts it. A failed
compile leaves the last accepted plan in place. Attaching a draft does not
move a campaign off the plan it was pinned to. The campaign database stays on
schema 3; procedure sessions live in their own archive.

The desktop timing budgets are not measured here. A first-time author session
is observed with a person, not asserted by this module.
"""

from __future__ import annotations

from .contract import PlanStore, publish
from .procedures import ProcedureError
from .state import SCHEMA_VERSION

# Declared in the release notes. None means the desktop run has not been measured.
BUDGETS = {"edit_ms": None, "command_ms": None, "load_ms": None, "measured": False}
# Scenario permissions for a GM-led table are a later contract.
DEFERRED = ("GM-01",)


class Shelf:
    """The last runnable release. A bad draft cannot replace it."""

    def __init__(self):
        self.store = PlanStore()
        self.published = None

    def publish(self, document: dict, ruleset_id: str = "draft") -> dict:
        kept = None if self.published is None else self.published["digest"]
        try:
            published = publish(document, ruleset_id=ruleset_id)
        except ProcedureError as exc:
            return {"ok": False, "diagnostics": list(exc.diagnostics), "kept": kept}
        self.store.add(published)
        self.published = published
        return {"ok": True, "digest": published["digest"], "kept": kept}

    def pin(self, campaign_id: str) -> dict:
        if self.published is None:
            raise ProcedureError("PLAN_UNAVAILABLE")
        return self.store.pin(self.published, campaign_id=campaign_id)

    def attach(self, pin: dict, draft: dict) -> dict:
        """A draft sits beside the campaign. The pin still names the old digest."""
        del draft
        return dict(pin)

    def resolve(self, pin: dict, procedure_id: str, inputs: dict | None = None, **kwargs):
        return self.store.resolve(pin, procedure_id, inputs, **kwargs)


def campaign_schema() -> int:
    """The live campaign store. Procedure archives do not change this number."""
    return SCHEMA_VERSION
