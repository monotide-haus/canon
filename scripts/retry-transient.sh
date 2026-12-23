#!/usr/bin/env bash
# Run a registry command again when the registry, not the command, failed (publish.yml `image` and `chart`).
#
#   retry-transient.sh <command> [argument...]
#
# At most 4 attempts, 5, 15 and 45 seconds apart, and only when the output of the failed attempt names a passing fault of the
# other side: HTTP 429 or 5xx, a timeout, a broken connection, or a registry that does not yet see what was just uploaded
# (0.61.5: `failed to perform "Tag" on destination: sha256:...: not found`). Any other failure ends at once with its own exit
# status. Both streams go to stdout. The command must be one that may run twice. RETRY_DELAYS replaces the pauses (tests).
set -uo pipefail
[ "$#" -gt 0 ] || { echo "usage: retry-transient.sh <command> [argument...]" >&2; exit 2; }

transient='(^|[^0-9])(429|50[0234]) (Too Many Requests|Internal Server Error|Bad Gateway|Service Unavailable|Gateway Time-?out)'
transient+='|(status|status code|response)[: ]+(429|50[0234])([^0-9]|$)'
transient+='|i/o timeout|TLS handshake timeout|context deadline exceeded|Client\.Timeout|connection reset by peer|connection refused|unexpected EOF|temporary failure in name resolution'
transient+='|failed to perform "[A-Za-z]+" on destination: .*: not found'

log=$(mktemp "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/retry-transient.XXXXXX")
trap 'rm -f "$log"' EXIT
read -r -a delays <<< "${RETRY_DELAYS:-5 15 45}"
attempt=1
while true; do
  "$@" 2>&1 | tee "$log"
  status=${PIPESTATUS[0]}
  [ "$status" -ne 0 ] || exit 0
  if [ "$attempt" -gt "${#delays[@]}" ] || ! grep -qiE "$transient" "$log"; then
    exit "$status"
  fi
  delay=${delays[$((attempt - 1))]}
  echo "::warning::attempt $attempt of $1 failed on a passing registry fault; again in ${delay}s"
  sleep "$delay"
  attempt=$((attempt + 1))
done
