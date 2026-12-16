#!/usr/bin/env bash
# The two smokes a release runs before anything is published (publish.yml
# `smoke-binary` and `smoke-install`). Each starts a container of
# an image pinned by digest, mounts what it tests, and runs the commands in it;
# the container gets no tool the image does not have except `git` (canon calls
# it), which the smoke installs itself. Run it where docker runs, on a binary
# built anywhere for the container's architecture:
#
#   scripts/release-smoke.sh binary  --binary PATH --image IMAGE --version X.Y.Z [--repo DIR]
#       The binary in the container: `--version` (must be X.Y.Z), `skills get canon`,
#       and `search` and `gate check` on the checkout DIR (SQLite FTS, the allocator,
#       git). debian:12 (glibc 2.36, where 0.41 died) and alpine (musl) both.
#
#   scripts/release-smoke.sh install --launcher TGZ --platform TGZ --image NODE_IMAGE --version X.Y.Z
#       The two tarballs a release publishes (the launcher and this architecture's
#       platform package), installed into a clean prefix of a Node image;
#       the launcher's `canon --version` must be X.Y.Z.
#
# Every smoke exits 0 when all its commands passed and 1 on the first that did not,
# printing what it ran and what came back.
set -euo pipefail

die() {
  echo "release-smoke: FAILED: $*" >&2
  exit 1
}

usage() {
  sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//' >&2
  exit 2
}

[ $# -ge 1 ] || usage
MODE=$1
shift

BINARY="" LAUNCHER="" PLATFORM="" IMAGE="" VERSION="" REPO=""
while [ $# -gt 0 ]; do
  case "$1" in
    --binary) BINARY=${2:?--binary needs a value}; shift 2 ;;
    --launcher) LAUNCHER=${2:?--launcher needs a value}; shift 2 ;;
    --platform) PLATFORM=${2:?--platform needs a value}; shift 2 ;;
    --image) IMAGE=${2:?--image needs a value}; shift 2 ;;
    --version) VERSION=${2:?--version needs a value}; shift 2 ;;
    --repo) REPO=${2:?--repo needs a value}; shift 2 ;;
    *) echo "release-smoke: unknown argument $1" >&2; usage ;;
  esac
done
[ -n "$IMAGE" ] || die "--image is required"
REPO=${REPO:-$PWD}
REPO=$(cd "$REPO" && pwd)

# The commands run in the container are a script file mounted read-only, not stdin: a command that reads stdin
# (canon, apt) must not be able to swallow the rest of the script.
WORK=$(mktemp -d)
cleanup_work() { rm -rf "$WORK"; }
trap cleanup_work EXIT

abspath() { (cd "$(dirname "$1")" && printf '%s/%s\n' "$PWD" "$(basename "$1")"); }

# A build row's artifact does not keep the executable bit; the checksum handoff travels beside the binary.
prepare_binary() {
  [ -f "$BINARY" ] || die "no binary at $BINARY"
  BINARY=$(abspath "$BINARY")
  BIN_DIR=$(dirname "$BINARY")
  BIN_NAME=$(basename "$BINARY")
  if [ -f "$BINARY.sha256" ]; then
    (cd "$BIN_DIR" && sha256sum -c "$BIN_NAME.sha256") || die "the checksum of $BINARY does not match its handoff"
  fi
  chmod +x "$BINARY"
}

# What a container runs first: `git` (canon calls it), and the safe.directory
# setting that keeps git from refusing a checkout the container's root does not own.
write_setup() {
  cat >"$WORK/setup.sh" <<'SH'
set -eu
pkgs=""
command -v git >/dev/null 2>&1 || pkgs="$pkgs git"
if [ -n "$pkgs" ]; then
  echo "+ install:$pkgs"
  if [ -f /etc/alpine-release ]; then
    apk add --no-cache --quiet $pkgs
  else
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq >/dev/null
    apt-get install -y -qq --no-install-recommends $pkgs >/dev/null
  fi
fi
git config --global --add safe.directory '*'
echo "image: $(. /etc/os-release && echo "$PRETTY_NAME")"
# The libc in the log: glibc prints its version here, musl prints its banner on stderr (and exits 1).
(ldd --version 2>&1 || true) | head -n 1
SH
}

case "$MODE" in
  binary)
    [ -n "$BINARY" ] && [ -n "$VERSION" ] || die "binary needs --binary and --version"
    prepare_binary
    write_setup
    cat >"$WORK/inner.sh" <<'SH'
set -eu
. /smoke/setup.sh
canon=/canon-bin/$BIN_NAME
fail() { echo "release-smoke: FAILED: $*" >&2; exit 1; }
echo "+ canon --version"
out=$("$canon" --version)
echo "$out"
[ "$out" = "canon $EXPECTED_VERSION" ] || fail "--version is '$out', the workspace version is $EXPECTED_VERSION"
echo "+ canon skills get canon"
size=$("$canon" skills get canon | wc -c)
echo "$size bytes"
[ "$size" -gt 1000 ] || fail "skills get canon printed almost nothing"
echo "+ canon search approval --json"
"$canon" search approval --json >/tmp/search.json || { head -c 2000 /tmp/search.json; fail "canon search exited non-zero"; }
echo "$(wc -c </tmp/search.json) bytes"
echo "+ canon gate check"
"$canon" gate check || fail "canon gate check exited non-zero"
echo "release-smoke binary: OK"
SH
    echo "release-smoke binary: $BINARY in $IMAGE (checkout $REPO)"
    docker run --rm \
      -e "EXPECTED_VERSION=$VERSION" -e "BIN_NAME=$BIN_NAME" \
      -v "$BIN_DIR:/canon-bin:ro" -v "$REPO:/repo" -v "$WORK:/smoke:ro" -w /repo \
      "$IMAGE" sh /smoke/inner.sh
    ;;

  install)
    [ -n "$LAUNCHER" ] && [ -n "$PLATFORM" ] && [ -n "$VERSION" ] || die "install needs --launcher, --platform and --version"
    [ -f "$LAUNCHER" ] || die "no launcher tarball at $LAUNCHER"
    [ -f "$PLATFORM" ] || die "no platform tarball at $PLATFORM"
    LAUNCHER=$(abspath "$LAUNCHER")
    PLATFORM=$(abspath "$PLATFORM")
    # Both tarballs in one install and no registry: the launcher's optionalDependencies name platform packages that are
    # not on npm yet in a first release, and the platform package it needs is the other tarball.
    cat >"$WORK/inner.sh" <<'SH'
set -eu
echo "image: $(. /etc/os-release && echo "$PRETTY_NAME"); node $(node --version); npm $(npm --version)"
prefix=/tmp/canon-prefix
echo "+ npm install -g --prefix $prefix --offline launcher.tgz platform.tgz"
npm install -g --prefix "$prefix" --offline --no-audit --no-fund --loglevel=error /tarballs/launcher.tgz /tarballs/platform.tgz
ls "$prefix/lib/node_modules/@monotide"
echo "+ canon --version"
out=$("$prefix/bin/canon" --version)
echo "$out"
[ "$out" = "canon $EXPECTED_VERSION" ] || { echo "release-smoke: FAILED: the installed canon says '$out', the workspace version is $EXPECTED_VERSION" >&2; exit 1; }
echo "release-smoke install: OK"
SH
    echo "release-smoke install: $(basename "$LAUNCHER") + $(basename "$PLATFORM") in $IMAGE"
    docker run --rm \
      -e "EXPECTED_VERSION=$VERSION" \
      -v "$LAUNCHER:/tarballs/launcher.tgz:ro" -v "$PLATFORM:/tarballs/platform.tgz:ro" -v "$WORK:/smoke:ro" \
      "$IMAGE" sh /smoke/inner.sh
    ;;

  *)
    echo "release-smoke: unknown smoke $MODE" >&2
    usage
    ;;
esac
