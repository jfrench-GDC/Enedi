#!/bin/sh
# Point the trusted base at the commit this event should be judged against.
#
# A pull request uses its base branch. A direct push to the default branch
# uses the previous tip: fetching that branch after the push would move
# origin/<default> onto the commit under test, and the range would be empty.
# Any other push or a manual run fetches the default branch as it is on origin.
set -eu

default=${ENEDI_CI_DEFAULT_BRANCH:?}
event=${GITHUB_EVENT_NAME:?}
before=${ENEDI_CI_BEFORE:-}
pr_head=${ENEDI_CI_PR_HEAD:-}

is_zero() {
    printf '%s' "$1" | grep -Eq '^0+$'
}

if [ "$event" = "pull_request" ]; then
    git fetch --no-tags origin "${GITHUB_BASE_REF:?}"
    if [ -n "$pr_head" ] && ! git cat-file -e "${pr_head}^{commit}" 2>/dev/null; then
        git fetch --no-tags origin "$pr_head"
    fi
elif [ "$event" = "push" ] && [ -n "$before" ] && ! is_zero "$before"; then
    git cat-file -e "${before}^{commit}" 2>/dev/null || git fetch --no-tags origin "$before"
    # A rewritten feature branch can leave its previous tip outside every
    # advertised ref. Fetch that commit for the range, but keep main trusted.
    if [ "${GITHUB_REF:-}" = "refs/heads/${default}" ]; then
        git update-ref "refs/remotes/origin/${default}" "$before"
    else
        git fetch --no-tags origin "$default"
    fi
else
    git fetch --no-tags origin "$default"
fi
