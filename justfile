# Fast local checks go through enedi-check.
# `just verify` is an alias of `just check` (the pre-commit family on the worktree).
# Milestone verification is `just verify-milestone` (`python tools/agent_ci.py`).
# That full script stays the milestone gate until a Rust replacement exists.
# `python -m tools.quality.commands verify` is still the heavier local bundle
# (acceptance, contrast, core tests, browser). It is not `just verify`.
# `just verify-release` runs the in-tree release gate and fails while a stage
# is unbuilt. Independent macOS and Windows packaging is the release level.
# This recipe does not claim that packaging ran.
#
# `just setup` sets core.hooksPath in a normal clone. A linked worktree shares
# that local config with the main checkout, so setup refuses there instead of
# writing the shared file.

setup:
    #!/usr/bin/env sh
    set -eu
    gitdir=$(cd "$(git rev-parse --git-dir)" && pwd)
    common=$(cd "$(git rev-parse --git-common-dir)" && pwd)
    if [ "$gitdir" = "$common" ]; then
        git config --local core.hooksPath .githooks
    else
        echo "just setup: refusing to set core.hooksPath." >&2
        echo "This linked worktree shares local git config with $common." >&2
        echo "Writing it would change the main checkout. Run just setup from a normal clone." >&2
        exit 1
    fi

check:
    #!/usr/bin/env sh
    set -eu
    if [ -x tools/enedi-check/target/debug/enedi-check ]; then
        exec tools/enedi-check/target/debug/enedi-check check
    fi
    exec cargo run --locked --quiet --manifest-path tools/enedi-check/Cargo.toml -- check

check-staged:
    #!/usr/bin/env sh
    set -eu
    if [ -x tools/enedi-check/target/debug/enedi-check ]; then
        exec tools/enedi-check/target/debug/enedi-check pre-commit
    fi
    exec cargo run --locked --quiet --manifest-path tools/enedi-check/Cargo.toml -- pre-commit

check-push:
    #!/usr/bin/env sh
    set -eu
    if [ -x tools/enedi-check/target/debug/enedi-check ]; then
        exec tools/enedi-check/target/debug/enedi-check pre-push
    fi
    exec cargo run --locked --quiet --manifest-path tools/enedi-check/Cargo.toml -- pre-push

check-migration:
    #!/usr/bin/env sh
    set -eu
    if [ -x tools/enedi-check/target/debug/enedi-check ]; then
        exec tools/enedi-check/target/debug/enedi-check migration
    fi
    exec cargo run --locked --quiet --manifest-path tools/enedi-check/Cargo.toml -- migration

verify: check

verify-milestone:
    python tools/agent_ci.py

verify-release:
    #!/usr/bin/env sh
    set -eu
    echo "Release verification is an independent macOS and Windows install, including packaging and cross-platform regression tests."
    echo "This recipe runs python -m tools.quality.commands verify-release."
    echo "That gate fails while a stage is unbuilt. A zero exit is not a packaging run, and this recipe does not skip the gate."
    exec python -m tools.quality.commands verify-release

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
