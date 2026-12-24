#!/usr/bin/env bash
# The canon server image, started the way the chart starts it, before publish.yml pushes it:
#
#   scripts/server-image-smoke.sh --image IMAGE --version X.Y.Z [--settings FILE]
#
# Both binaries have the version, git and git-lfs are there, DuckDB loads its extensions without a network, the user is not root, the
# web pages are there; then the server runs with a
# read-only root, no capabilities, a tmpfs and an empty volume, and `/healthz` answers with the version although the code host
# in the settings does not exist. FILE replaces the
# settings of this script, with the same paths. Exit 0 when all of it holds, 1 on the first that does not. Needs docker.
set -euo pipefail

IMAGE="" VERSION="" SETTINGS=""
while [ $# -gt 0 ]; do
  case "$1" in
    --image) IMAGE=${2:?--image needs a value}; shift 2 ;;
    --version) VERSION=${2:?--version needs a value}; shift 2 ;;
    --settings) SETTINGS=${2:?--settings needs a value}; shift 2 ;;
    *) echo "server-image-smoke: unknown argument $1" >&2; exit 2 ;;
  esac
done
[ -n "$IMAGE" ] && [ -n "$VERSION" ] || { echo "server-image-smoke: --image and --version are required" >&2; exit 2; }

WORK=$(mktemp -d)
NAME="canon-server-smoke-$$"
cleanup() {
  docker rm -f "$NAME" >/dev/null 2>&1 || true
  docker volume rm "$NAME" >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT
fail() {
  echo "server-image-smoke: FAILED: $*" >&2
  docker logs "$NAME" >&2 2>/dev/null || true
  exit 1
}
run() { docker run --rm --read-only --entrypoint "$1" "$IMAGE" "${@:2}"; }

got=$(run canon-server --version)
[ "$(jq -r .data.version <<<"$got")" = "$VERSION" ] || fail "canon-server --version is '$got', not $VERSION"
got=$(run canon --version)
[ "$got" = "canon $VERSION" ] || fail "canon --version is '$got', not $VERSION"
run git --version
run git lfs version
duckdb=/usr/lib/canon/duckdb
load="SET autoinstall_known_extensions = false; SET autoload_known_extensions = false;"
for extension in ducklake postgres_scanner httpfs; do load+=" LOAD '$duckdb/$extension.duckdb_extension';"; done
got=$(docker run --rm --read-only --network none --cap-drop ALL --entrypoint "$duckdb/duckdb" "$IMAGE" -batch -bail -noheader -list -init /dev/null \
  -c "$load SELECT count(*) FROM duckdb_extensions() WHERE loaded AND extension_name IN ('ducklake', 'postgres_scanner', 'httpfs')") || fail "DuckDB does not load its extensions"
[ "$got" = 3 ] || fail "DuckDB loaded '$got' of its 3 extensions"
[ "$(run id -u)" = 1000 ] || fail "the image does not run as uid 1000"
run test -f /usr/share/canon/web/web.html || fail "the image has no web pages"

mkdir -p "$WORK/etc/mirror" "$WORK/etc/approvers" "$WORK/etc/github" "$WORK/etc/archive"
if [ -n "$SETTINGS" ]; then
  cp "$SETTINGS" "$WORK/etc/canon-server.yaml"
else
  cat >"$WORK/etc/canon-server.yaml" <<'YAML'
url: https://canon.example.com
data: /var/lib/canon
owners: [{name: acme, code: mirror}]
mirror:
  url: https://git.example.com
  usernameFile: /etc/canon/mirror/username
  tokenFile: /etc/canon/mirror/token
YAML
fi
echo reader >"$WORK/etc/mirror/username"
echo not-a-secret >"$WORK/etc/mirror/token"
echo 'Ana=sub-1' >"$WORK/etc/approvers/approvers"
echo 1 >"$WORK/etc/github/app-id"
echo not-a-secret | tee "$WORK/etc/github/private-key.pem" >"$WORK/etc/github/webhook-secret"
echo 'host=db.example.com dbname=lake user=canon password=not-a-secret' >"$WORK/etc/archive/catalog"
echo not-a-secret | tee "$WORK/etc/archive/access-key-id" >"$WORK/etc/archive/secret-access-key"
# the container's user is not the one who runs this
chmod -R a+rX "$WORK"

docker run -d --name "$NAME" --read-only --cap-drop ALL --security-opt no-new-privileges \
  -p 127.0.0.1::8080 --tmpfs /tmp:size=64m --tmpfs /var/backup/canon:uid=1000,gid=1000 -v "$NAME:/var/lib/canon" -v "$WORK/etc:/etc/canon:ro" "$IMAGE" >/dev/null
address=$(docker port "$NAME" 8080/tcp | head -n 1)
answer=""
for _ in $(seq 60); do
  answer=$(curl -fs --max-time 5 "http://$address/healthz") && break
  [ "$(docker inspect -f '{{.State.Running}}' "$NAME")" = true ] || fail "the server stopped"
  sleep 0.5
done
[ "$(jq -r '"\(.ok) \(.version)"' <<<"${answer:-null}" 2>/dev/null)" = "true $VERSION" ] || fail "/healthz answered '$answer'"
echo "/healthz: $answer"
started=$SECONDS
docker stop --time 30 "$NAME" >/dev/null
[ $((SECONDS - started)) -lt 10 ] || fail "a stop signal did not end the server within 10 seconds"
echo "server-image-smoke: OK"
