# Agent checks. `just verify` runs acceptance, contrast, the Rust core tests,
# and the browser tests. Studio, visual, accessibility, architecture, capture,
# and compare-reference are recorded as unbuilt and do not fail this command.
# `just verify-release` requires every one of those stages.
# `just review` lists the acceptance register and fails while any item is open.

verify:
    python -m tools.quality.commands verify

verify-release:
    python -m tools.quality.commands verify-release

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
