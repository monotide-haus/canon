#!/usr/bin/env bash
# Pre-release compatibility check between a candidate `canon` binary and the installed `forca` CLI.
# Verifies that `canon works open`, checkpoint (`works save`), and `canon works close` work cleanly
# alongside `forca`'s installed version (including `--what-changed` and `[from --outcome] ` fallback reporting).
set -euo pipefail

CANON_BIN="${1:-target/debug/canon}"
if [[ ! -x "$CANON_BIN" ]]; then
  echo "error: canon binary not executable at '$CANON_BIN'" >&2
  exit 1
fi
CANON_BIN="$(cd "$(dirname "$CANON_BIN")" && pwd)/$(basename "$CANON_BIN")"

TMP_BASE="${TMPDIR:-/Volumes/External/temp}"
if [[ ! -d "$TMP_BASE" ]]; then
  TMP_BASE="${RUNNER_TEMP:-$(pwd)/target}"
fi
mkdir -p "$TMP_BASE"
WORK_DIR="$(mktemp -d "${TMP_BASE}/canon-forca-compat.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

REPO="$WORK_DIR/repo"
mkdir -p "$REPO"
git -C "$REPO" init -q
git -C "$REPO" config user.name "Canon Compat"
git -C "$REPO" config user.email "compat@canon.local"

"$CANON_BIN" --repo "$REPO" init --json >/dev/null
git -C "$REPO" add -A
git -C "$REPO" commit -q -m "init"

export CANON_ROLE=orchestrator
export CANON_ACTOR=compat-bot
export CANON_SESSION=compat-session-1

# 1. Open -> checkpoint -> close with explicit `--what-changed`
OPEN_JSON="$("$CANON_BIN" --repo "$REPO" works open standing#branches \
  --title "Compat check explicit" \
  --work-kind fix \
  --deliver code=compat-bot \
  --looked code=canon \
  --words code=compat \
  --json)"
WORK_ID="$(printf '%s' "$OPEN_JSON" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d.get("ok"), d; print(d["data"]["id"])')"

echo "fix" > "$REPO/fix.txt"
git -C "$REPO" add fix.txt
git -C "$REPO" commit -q -m "fix"
SHA="$(git -C "$REPO" rev-parse HEAD)"

echo "checkpoint ok" > "$WORK_DIR/draft.txt"
"$CANON_BIN" --repo "$REPO" works save "$WORK_ID" --file "$WORK_DIR/draft.txt" --json >/dev/null

CLOSE_JSON="$("$CANON_BIN" --repo "$REPO" works close "$WORK_ID" \
  --delivered "code=$SHA" \
  --what-changed "Verified explicit closing summary with candidate canon binary" \
  --verified-at "$SHA" \
  --observation-surface repo-test \
  --json)"
printf '%s' "$CLOSE_JSON" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d.get("ok"), d'

# 2. Open -> close with `[from --outcome] ` fallback format (what `forca 0.160.141+` emits)
OPEN2_JSON="$("$CANON_BIN" --repo "$REPO" works open standing#branches \
  --because "after:$WORK_ID" \
  --title "Compat check outcome fallback" \
  --work-kind fix \
  --deliver code=compat-bot \
  --looked code=canon \
  --words code=compat2 \
  --json)"
WORK2_ID="$(printf '%s' "$OPEN2_JSON" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d.get("ok"), d; print(d["data"]["id"])')"

CLOSE2_JSON="$("$CANON_BIN" --repo "$REPO" works close "$WORK2_ID" \
  --delivered "code=$SHA" \
  --what-changed "[from --outcome] Carried outcome summary from forca handoff complete" \
  --json)"
printf '%s' "$CLOSE2_JSON" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d.get("ok"), d'

# 3. Verify `works report` separates explicitWhatChanged=1 vs outcomeFallback=1
REPORT_JSON="$("$CANON_BIN" --repo "$REPO" works report --json)"
printf '%s' "$REPORT_JSON" | python3 -c '
import json, sys
d = json.load(sys.stdin)
assert d.get("ok"), d
s = d["data"]["summary"]
assert s["explicitWhatChanged"] == 1, f"expected explicitWhatChanged=1, got {s}"
assert s["outcomeFallback"] == 1, f"expected outcomeFallback=1, got {s}"
data = d["data"]
assert len(data["daily"]) >= 1, f"expected daily counts, got {data}"
print("canon works report separation OK:", s)
'

# 4. If `forca` is installed on PATH, verify `forca handoff complete --help` advertises `--what-changed`
if command -v forca >/dev/null 2>&1; then
  FORCA_VER="$(forca --version 2>/dev/null || echo unknown)"
  echo "Detected installed $FORCA_VER"
  if forca handoff complete --help 2>&1 | grep -q -- '--what-changed'; then
    echo "forca handoff complete --what-changed flag verified"
  else
    echo "error: installed $FORCA_VER lacks --what-changed on 'forca handoff complete' (incompatible with canon 0.78+)" >&2
    exit 1
  fi
else
  echo "note: forca binary not on PATH; skipped live forca flag check"
fi

echo "PASS: canon-forca compatibility check succeeded"
