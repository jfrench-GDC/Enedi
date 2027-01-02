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
    cargo enedi quality verify

verify-milestone:
    cargo enedi gate

# Every stage that one computer can run, in about an hour. The Studio workflow builds
# and plays the packages on a Mac and on Windows.
verify-release:
    cargo enedi quality verify-release

verify-acceptance:
    cargo enedi quality verify-acceptance

verify-older:
    cargo enedi quality verify-older

verify-regression:
    cargo enedi quality verify-regression

verify-engine:
    cargo enedi quality verify-engine

verify-browser:
    cargo enedi quality verify-browser

verify-studio:
    cargo enedi quality verify-studio

verify-visual:
    cargo enedi quality verify-visual

verify-accessibility:
    cargo enedi quality verify-accessibility

verify-architecture:
    cargo enedi quality verify-architecture

capture-studio:
    cargo enedi quality capture-studio

approve-studio:
    cargo enedi quality approve-studio

compare-reference:
    cargo enedi quality compare-reference

review:
    cargo enedi quality review
