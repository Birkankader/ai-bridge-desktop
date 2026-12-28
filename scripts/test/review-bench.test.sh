#!/usr/bin/env bash
# The review benchmark's cases and its grading, without a model: every planted defect is where its
# case says, and a perfect, a silent and a made-up review are graded as what they are.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

PYTHONDONTWRITEBYTECODE=1 bash "$ROOT/scripts/build.sh" review-bench --self-test
