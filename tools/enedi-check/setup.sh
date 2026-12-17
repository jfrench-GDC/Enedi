#!/bin/sh
# Point a normal clone at .githooks and check that the hook scripts can run.
# A linked worktree shares local git config with the main checkout, so this
# refuses to write that file. If the main checkout already selected .githooks,
# the worktree is checked and left alone.
set -eu
cd "$(git rev-parse --show-toplevel)"
fail=0
for hook in .githooks/pre-commit .githooks/pre-push .githooks/commit-msg; do
    if [ ! -f "$hook" ]; then
        echo "just setup: missing $hook" >&2
        fail=1
    elif [ ! -x "$hook" ]; then
        echo "just setup: $hook is not executable" >&2
        fail=1
    fi
done
if [ ! -x tools/enedi-check/run.sh ]; then
    echo "just setup: tools/enedi-check/run.sh is not executable" >&2
    fail=1
fi
if [ "$fail" != 0 ]; then
    exit 1
fi
gitdir=$(cd "$(git rev-parse --git-dir)" && pwd)
common=$(cd "$(git rev-parse --git-common-dir)" && pwd)
if [ "$gitdir" = "$common" ]; then
    git config --local core.hooksPath .githooks
    echo "core.hooksPath=.githooks"
else
    current=$(git config --local --get core.hooksPath || true)
    if [ "$current" = ".githooks" ]; then
        echo "linked worktree: core.hooksPath is already .githooks"
    else
        echo "just setup: refusing to set core.hooksPath." >&2
        echo "This linked worktree shares local git config with $common." >&2
        echo "Writing it would change the main checkout. Run just setup from a normal clone." >&2
        exit 1
    fi
fi
configured=$(git config --get core.hooksPath || true)
if [ "$configured" != ".githooks" ]; then
    echo "just setup: core.hooksPath is '$configured', expected .githooks" >&2
    exit 1
fi
echo "hooks installed"
