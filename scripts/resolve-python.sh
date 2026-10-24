# shellcheck shell=bash
# resolve-python.sh — find a Python 3 interpreter for the repo's build scripts.
# Sourced by scripts/build.sh (source-zip, update-repo-test) and distribution/release_site.sh.
#
# resolve_python [MIN_MINOR]
#   Sets the PYTHON array to the first of `python3`, `python`, `py -3` that runs Python
#   3.MIN_MINOR or newer (default 3.0) and returns 0; prints an error and returns 1 when none
#   does. Each candidate is run, not just looked up: on Windows `python3` is often the Microsoft
#   Store alias, which is on PATH but only opens the Store, and an old `python` can be Python 2.
#   Usage: resolve_python 11 && "${PYTHON[@]}" script.py
resolve_python() {
  local min_minor="${1:-0}" candidate
  local -a cmd
  # shellcheck disable=SC2034  # PYTHON is read by the caller
  PYTHON=()
  for candidate in "python3" "python" "py -3"; do
    read -r -a cmd <<< "$candidate"
    command -v "${cmd[0]}" >/dev/null 2>&1 || continue
    if "${cmd[@]}" -c 'import sys; sys.exit(not (sys.version_info[0] == 3 and sys.version_info[1] >= int(sys.argv[1])))' \
        "$min_minor" >/dev/null 2>&1; then
      # shellcheck disable=SC2034
      PYTHON=("${cmd[@]}")
      return 0
    fi
  done
  echo "Python 3.${min_minor}+ not found (tried python3, python, py -3)." >&2
  return 1
}
