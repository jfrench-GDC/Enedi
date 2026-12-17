# `just setup` installs .githooks on a normal clone and checks the scripts.
# A linked worktree refuses to write the shared git config.
# `just check` is the fast worktree pass. `just check-staged` reads the index.
# `just check-push` checks the commits HEAD is ahead of its upstream, including
# when stdin is not a terminal. The pre-push hook still reads the refs Git writes.
# `just verify` is the existing acceptance, contrast, Rust, and browser bundle.
# It is not the fast checker. Milestone verification is `just verify-milestone`.

setup:
    tools/enedi-check/setup.sh

check:
    #!/usr/bin/env sh
    set -eu
    root=$(git rev-parse --show-toplevel)
    exec "$root/tools/enedi-check/run.sh" "$root" check

check-staged:
    #!/usr/bin/env sh
    set -eu
    root=$(git rev-parse --show-toplevel)
    exec "$root/tools/enedi-check/run.sh" "$root" pre-commit

check-push:
    #!/usr/bin/env sh
    set -eu
    root=$(git rev-parse --show-toplevel)
    exec "$root/tools/enedi-check/run.sh" "$root" pre-push --outgoing

check-migration:
    #!/usr/bin/env sh
    set -eu
    root=$(git rev-parse --show-toplevel)
    exec "$root/tools/enedi-check/run.sh" "$root" migration

verify:
    python -m tools.quality.commands verify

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
