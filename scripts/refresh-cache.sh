#!/usr/bin/env bash
# Delete cached weather snapshots from Workers KV and refetch them by calling
# the deployed /weather endpoint for every language. Run after each deploy so
# no request is served from a snapshot built by the old code.
#
# Usage: scripts/refresh-cache.sh <base-url>
# The base URL can also come from WEATHER_BASE_URL.
# WRANGLER_CONFIG selects the Wrangler config file (default: wrangler.toml).
set -euo pipefail

BINDING="${WEATHER_KV_BINDING:-WEATHER_CACHE}"
BASE_URL="${1:-${WEATHER_BASE_URL:-}}"
CFG="${WRANGLER_CONFIG:-wrangler.toml}"
PREFIX="weather:snapshot:"
LANGS=("en" "zh-hk" "zh-cn")

if [ -z "$BASE_URL" ]; then
  echo "usage: $0 <base-url>   (or set WEATHER_BASE_URL)" >&2
  exit 2
fi
BASE_URL="${BASE_URL%/}"

list_keys() {
  npx -y wrangler@4 kv key list --binding "$BINDING" --remote --prefix "$PREFIX" -c "$CFG" 2>/dev/null \
    | python3 -c '
import json, sys
raw = sys.stdin.read()
start = raw.find("[")
if start == -1:
    sys.exit(0)
for entry in json.loads(raw[start:]):
    print(entry["name"])
'
}

keys=$(list_keys)
if [ -n "$keys" ]; then
  while IFS= read -r key; do
    [ -z "$key" ] && continue
    npx -y wrangler@4 kv key delete "$key" --binding "$BINDING" --remote -c "$CFG" >/dev/null 2>&1
    echo "deleted cache key $key"
  done <<< "$keys"
else
  echo "no cache keys to delete"
fi

for lang in "${LANGS[@]}"; do
  status=$(curl -fsS -m 30 -o /dev/null -w '%{http_code}' "$BASE_URL/weather?lang=$lang&unit=C")
  echo "warmed cache for $lang (HTTP $status)"
done
