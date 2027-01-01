#!/usr/bin/env bash
# Check the shop against the real services, on a temporary copy of the store.
#
#   tools/check-shop.sh
#
# The copy is a Neon branch: its own database, sign-in service and package
# storage. The live store is only read, to make it. The copy is deleted at the
# end, and expires by itself after two hours if this is interrupted.
# Needs Rust, Node and an account that can open the "Enedi Platform" project.
# The first run opens a browser to sign in to Neon. To use another Neon sign-in
# or project, set NEON_PROFILE or ENEDI_NEON_PROJECT.
set -euo pipefail
umask 077

PROJECT=${ENEDI_NEON_PROJECT:-muddy-mud-27124262}
DATABASE=enedi
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
copy=""

neon() { (cd "$work" && npx --yes neonctl@9.25.0 "$@"); }

# Messages go to stderr: this can run while a failed command's output is hidden.
finish() {
  local code=$?
  trap - EXIT
  if [[ -n "$copy" ]]; then
    if neon branches delete "$copy" --project-id "$PROJECT" >/dev/null; then
      echo "Deleted the copy." >&2
    else
      echo "The copy $copy was not deleted. It expires by itself within two hours." >&2
    fi
  fi
  rm -rf "$work"
  exit "$code"
}
trap finish EXIT
trap 'exit 130' INT TERM

echo "Looking for the store in Neon. Sign in if a browser opens."
if ! neon projects get "$PROJECT" --output json >/dev/null 2>"$work/error"; then
  {
    grep -v '^npm notice' "$work/error" || true
    echo
    echo "This Neon sign-in cannot open the project $PROJECT."
    if [[ -n "${NEON_API_KEY:-}" ]]; then
      echo "NEON_API_KEY is set here, so Neon uses that key and not your browser sign-in."
      echo "Run 'unset NEON_API_KEY' and try again."
    fi
    echo "It is signed in as:"
    neon me 2>/dev/null || true
    echo
    echo "To sign in with the account that owns \"Enedi Platform\", and keep this one:"
    echo "  npx neonctl@9.25.0 login --profile enedi"
    echo "  NEON_PROFILE=enedi $0"
    echo "If the store is in another project, copy its id from Neon's project settings:"
    echo "  ENEDI_NEON_PROJECT=<id> $0"
  } >&2
  exit 1
fi

cargo build --locked --quiet --manifest-path "$root/core/Cargo.toml" \
  --bin check_shop --bin enedi_platform_host
check="$root/core/target/debug/check_shop"
shop="$root/platform/functions/shop"
sh "$root/platform/services/build-wasm.sh" >/dev/null
(cd "$shop" && npm ci --silent --no-fund --no-audit)

expires=$("$check" in-two-hours)
echo "Making a temporary copy of the store."
neon branches create --project-id "$PROJECT" --name "shop-check-$(date +%s)" \
  --expires-at "$expires" --no-secrets --output json >"$work/branch.json"
copy=$("$check" branch-id <"$work/branch.json")

neon env pull --project-id "$PROJECT" --branch "$copy" --file "$work/keys.env" \
  --service auth --service object-storage >/dev/null
owner=$(neon databases list --project-id "$PROJECT" --branch "$copy" --output json |
  "$check" owner-of "$DATABASE")
{
  echo
  echo "NEON_BRANCH_ID=$copy"
  echo "DATABASE_URL=$(neon connection-string "$copy" --project-id "$PROJECT" --database-name "$DATABASE" --role-name "$owner")"
} >>"$work/keys.env"

"$check" "$work/keys.env" "$shop"
