"""Shared outcome shape every rules engine returns to the session and UI."""
from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any


@dataclass(frozen=True)
class Outcome:
    """A resolved attempt. ``success`` is the coarse gate; ``level`` carries degrees."""

    success: bool
    natural: int | float = 0
    total: int | float = 0
    modifier: int | float = 0
    difficulty: str | int | float | None = None
    level: str = ""
    margin: int | float = 0
    detail: dict[str, Any] = field(default_factory=dict)

    def to_dict(self) -> dict:
        out = {
            "success": self.success,
            "natural": self.natural,
            "total": self.total,
            "modifier": self.modifier,
            "difficulty": self.difficulty,
            "level": self.level or ("success" if self.success else "fail"),
            "margin": self.margin,
            "dc": self.difficulty if isinstance(self.difficulty, (int, float)) else None,
        }
        out.update(self.detail)
        return out
