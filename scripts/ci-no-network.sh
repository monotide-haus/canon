#!/usr/bin/env bash
# Run a command as the calling user in a network namespace that has loopback and nothing else (test.yml `offline` and
# `corpus`): what the command prints and exits with is the command's own.
#
# Usage: scripts/ci-no-network.sh <command> [argument...]
set -euo pipefail
[ "$#" -gt 0 ] || { echo "usage: ci-no-network.sh <command> [argument...]" >&2; exit 2; }
# Ubuntu's AppArmor refuses unprivileged user namespaces; the runner is ours for the job.
if sysctl -n kernel.apparmor_restrict_unprivileged_userns >/dev/null 2>&1; then
  sudo sysctl -q -w kernel.apparmor_restrict_unprivileged_userns=0
fi
# shellcheck disable=SC2016 # the inner shell expands them
exec unshare --user --map-root-user --net -- bash -euo pipefail -c '
  ip link set lo up
  uid=$1 gid=$2
  shift 2
  exec unshare --user --map-user="$uid" --map-group="$gid" -- "$@"
' _ "$(id -u)" "$(id -g)" "$@"
