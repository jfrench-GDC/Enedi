#!/usr/bin/env bash
# release.sh build|copy|live    Shop release of main at a2454fd.
set -euo pipefail
umask 077
export LC_ALL=en_US.UTF-8 NEON_PROFILE=${NEON_PROFILE:-shop-release}
P=${ENEDI_NEON_PROJECT:?the Neon project id}; LIVE=br-falling-salad-bge6drs1
COMMIT=a2454fdbeb282532542372c7bff38954fea30d8c
W="$HOME/enedi-shop-release"; S="$W/src-a2454fd"
HERE=$(cd "$(dirname "$0")" && pwd)
SQL="$S/platform/accounts_store.sql"; PKG="$S/platform/functions/shop/package.json"
LIVE_HOST=ep-orange-violet-bgpbc8fe
neon() { (cd "$W" && npx --yes neonctl@9.25.0 "$@"); }
hashes() {
  shasum -a 256 -c - <<H
a97c073fe6ab68248c997ace50f9428468a30a69b42a0b139f45b24aeae2948f  $S/platform/functions/shop/dist/index.mjs
95300f6d275f73b6edbc91d9f79a2447a4dd044bcc7c1c7c9df5caa33d307345  $S/platform/functions/socialsync/dist/index.mjs
H
  echo "86f1909efbf923acf6a39fd11b60c97e6e02943dcbbf8a4b8e4b25d1c366f1db  $SQL" | shasum -a 256 -c -
  for f in shop socialsync; do test -s "$S/platform/functions/$f/dist/enedi_platform.wasm"; done
}
case "${1:-}" in
build)
  mkdir -p "$W"
  [ -d "$S" ] || git clone -q https://github.com/jfrench-GDC/Enedi "$S"
  git -C "$S" checkout -q --detach "$COMMIT"
  "$S/platform/services/build-wasm.sh"
  for f in shop socialsync; do
    (cd "$S/platform/functions/$f" && npm ci --silent --no-fund --no-audit && npm run bundle >/dev/null && npm test 2>&1 | grep -E '^. (pass|fail)')
  done
  hashes
  cargo build --locked --quiet --manifest-path "$S/core/Cargo.toml" --bin check_shop --bin enedi_platform_host ;;
copy)
  hashes
  neon projects get "$P" --output json >/dev/null
  T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
  EXP=$(python3 -c 'import datetime as d; print((d.datetime.now(d.timezone.utc)+d.timedelta(hours=2)).strftime("%Y-%m-%dT%H:%M:%SZ"))')
  neon branches create --project-id "$P" --name "shop-release-$(date +%s)" --expires-at "$EXP" --no-secrets --output json >"$T/b.json"
  C=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["branch"]["id"])' "$T/b.json")
  [ -n "$C" ] && [ "$C" != "$LIVE" ]; echo "copy: $C"
  neon env pull --project-id "$P" --branch "$C" --file "$T/keys.env" --service auth --service object-storage >/dev/null
  url() { neon connection-string "$C" --project-id "$P" --database-name enedi --role-name "$1"; }
  OWNER=$(neon databases list --project-id "$P" --branch "$C" --output json | python3 -c 'import json,sys; print(next(d["owner_name"] for d in json.load(sys.stdin) if d["name"]=="enedi"))')
  AUTH=$(grep '^NEON_AUTH_BASE_URL=' "$T/keys.env" | cut -d= -f2- | tr -d "\"'")
  [ -n "$AUTH" ]
  printf '\nNEON_BRANCH_ID=%s\nDATABASE_URL=%s\n' "$C" "$(url "$OWNER")" >>"$T/keys.env"
  # The database first, as on the live store, then hiding and editing through the copy's own Data API.
  DATABASE_URL=$(url "$OWNER") node "$HERE/apply.mjs" "$SQL" "$PKG"
  neon data-api get --project-id "$P" --branch "$C" --database enedi --output json 2>/dev/null | grep -q 'https://' ||
    neon data-api create --project-id "$P" --branch "$C" --database enedi --auth-provider neon_auth --skip-auth-schema --db-anon-role anonymous --output json >/dev/null
  neon data-api refresh-schema --project-id "$P" --branch "$C" --database enedi >/dev/null
  API=$(neon data-api get --project-id "$P" --branch "$C" --database enedi --output json | grep -o 'https://[^"]*' | head -1)
  sleep 10
  DATABASE_URL=$(url "$OWNER") AUTH="$AUTH" API="$API" LIVE_HOST="$LIVE_HOST" node "$HERE/admin-check.mjs" "$PKG"
  # The copy inherits the live secrets, so both must be replaced with the copy's own.
  # On a copy neonctl waits 10 minutes and reports a timeout although it worked, so both run at once.
  for f in shop:shopsvc socialsync:socialsync; do
    n=${f%%:*}; u=$(url "${f##*:}")
    neon functions deploy "$n" --no-bundle --src "$S/platform/functions/$n/dist" --project-id "$P" --branch "$C" --env "DATABASE_URL=$u" --env "AUTH_BASE_URL=$AUTH" >/dev/null 2>&1 &
  done
  B="https://$C"; E=compute.c-9.eu-central-1.aws.neon.tech
  for i in $(seq 1 40); do
    a=$(curl -s -o /dev/null -X POST -w '%{http_code}' "$B-shop.$E/install" || true)
    [ "$a" = 401 ] && neon functions get shop --project-id "$P" --branch "$C" --output json 2>/dev/null | grep -q '"completed"' && break
    sleep 10
  done
  sleep 65
  neon functions list --project-id "$P" --branch "$C"
  mkdir "$T/fwd"
  cat >"$T/fwd/serve.mjs" <<JS
import { createServer } from 'node:http';
const base = '$B-shop.$E';
createServer(async (q, r) => {
  const parts = []; for await (const p of q) parts.push(p);
  const headers = { 'content-type': 'application/json' };
  if (q.headers.authorization) headers.authorization = q.headers.authorization;
  const t = Date.now();
  const a = await fetch(base + q.url, { method: q.method, headers, body: parts.length ? Buffer.concat(parts) : undefined });
  const body = Buffer.from(await a.arrayBuffer());
  console.error('     ' + q.url + ' ' + a.status + ' ' + (Date.now() - t) + ' ms');
  r.writeHead(a.status, { 'content-type': 'application/json' }); r.end(body);
}).listen(0, '127.0.0.1', function () { console.log('http://127.0.0.1:' + this.address().port); });
JS
  curl -s -X POST -w ' install %{http_code}\n' "$B-shop.$E/install"
  curl -s -X POST -w ' socialsync %{http_code}\n' "$B-socialsync.$E/"
  code=0
  "$S/core/target/debug/check_shop" "$T/keys.env" "$T/fwd" || code=$?
  echo "check_shop exit $code"
  wait || true
  exit "$code" ;;
live)
  hashes
  OWNER=$(neon databases list --project-id "$P" --branch "$LIVE" --output json | python3 -c 'import json,sys; print(next(d["owner_name"] for d in json.load(sys.stdin) if d["name"]=="enedi"))')
  DATABASE_URL=$(neon connection-string "$LIVE" --project-id "$P" --database-name enedi --role-name "$OWNER") node "$HERE/apply.mjs" "$SQL" "$PKG"
  neon data-api refresh-schema --project-id "$P" --branch "$LIVE" --database enedi >/dev/null
  for f in shop; do
    echo "deploying $f to the live branch"
    neon functions deploy "$f" --no-bundle --src "$S/platform/functions/$f/dist" --project-id "$P" --branch "$LIVE"
    neon functions get "$f" --project-id "$P" --branch "$LIVE"
  done ;;
*) echo "build, copy or live"; exit 2 ;;
esac
