#!/usr/bin/env bash
# clear-cache.sh - delete the build outputs of the desktop app and its webview.
# Deletes only the folders listed below, inside this checkout. It never touches ~/.ai-bridge
# (user data) or anything else in the home directory.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"

# Refuse to run from anything that is not this repository's root.
if [ ! -f "$ROOT/desktop/Cargo.toml" ] || [ ! -d "$ROOT/webview" ]; then
  echo "clear-cache.sh: $ROOT is not the AI Bridge repository root" >&2
  exit 1
fi

echo "=== Clearing build caches ==="

dirs=(
  "$ROOT/desktop/target"
  "$ROOT/webview/dist"
  "$ROOT/webview/node_modules/.vite"
  "$ROOT/dist"
)

for d in "${dirs[@]}"; do
  if [ -d "$d" ]; then
    echo "  rm: $d"
    rm -rf "$d"
  fi
done

echo "=== Done ==="
