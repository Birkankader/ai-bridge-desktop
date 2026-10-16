#!/usr/bin/env bash
# Compatibility entry point: all builds use the shared AI Bridge build wrapper.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
exec bash "$SCRIPT_DIR/build.sh" all
