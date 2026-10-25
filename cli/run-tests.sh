#!/usr/bin/env bash
# run-tests.sh — standalone bats runner for the cli package.
#
# Usage:
#   ./cli/run-tests.sh                     # run all *.bats in cli/test/
#   ./cli/run-tests.sh test/i18n.bats      # run a specific file
#   ./cli/run-tests.sh test/*.bats         # custom glob
#
# Also reachable via: ./scripts/build.sh cli-test [args]

set -euo pipefail

CLI_DIR="$(cd "$(dirname "$0")" && pwd)"
BATS="$CLI_DIR/test/bats-core/bin/bats"

if [[ ! -x "$BATS" ]]; then
  echo "Error: bats not found at $BATS" >&2
  echo "bats-core is tracked in this repository; restore it with: git checkout -- cli/test/bats-core" >&2
  exit 1
fi

# Default: run every .bats file under test/ (not nested helpers)
shopt -s nullglob
files=("$CLI_DIR/test"/*.bats)
shopt -u nullglob

if [[ ${#files[@]} -eq 0 ]]; then
  echo "No .bats files found in $CLI_DIR/test/" >&2
  exit 1
fi

# bats under Git Bash cannot run a test whose name has a non-ASCII character
# ("unknown test name") and only warns that fewer tests ran. Keep names ASCII,
# so every OS runs every test.
if non_ascii=$(LC_ALL=C grep -n '^[[:space:]]*@test .*[^[:print:][:space:]]' "${files[@]}"); then
  echo "Error: bats test names must be ASCII:" >&2
  echo "$non_ascii" >&2
  exit 1
fi

if [[ $# -gt 0 ]]; then
  exec "$BATS" "$@"
fi

exec "$BATS" "${files[@]}"
