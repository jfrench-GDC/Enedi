# Agent checks. `just verify` runs the gates that exist.
# `just review` lists the acceptance register and fails while any item is open.
# Commands whose tooling is not built yet fail with a reason.

verify:
    python -m tools.quality.commands verify

verify-acceptance:
    python -m tools.quality.commands verify-acceptance

verify-engine:
    python -m tools.quality.commands verify-engine

verify-browser:
    python -m tools.quality.commands verify-browser

verify-studio:
    python -m tools.quality.commands verify-studio

verify-visual:
    python -m tools.quality.commands verify-visual

verify-accessibility:
    python -m tools.quality.commands verify-accessibility

verify-architecture:
    python -m tools.quality.commands verify-architecture

capture-studio:
    python -m tools.quality.commands capture-studio

compare-reference:
    python -m tools.quality.commands compare-reference

review:
    python -m tools.quality.commands review
