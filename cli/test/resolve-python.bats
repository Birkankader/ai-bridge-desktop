#!/usr/bin/env bats
# Covers scripts/resolve-python.sh, the Python 3 lookup (python3, python, py -3) shared by
# scripts/build.sh (source-zip, update-repo-test) and distribution/release_site.sh.
# It lives in the cli suite so `build.sh cli-test` runs it; it is pure bash and needs no
# build output. Every test mocks all three candidate names, so a real interpreter on the machine
# can never answer.
load 'helpers/common'

setup() {
  isolate_env
  export PATH="$MOCK_BIN:/usr/bin:/bin"
  source "$CLI_ROOT/../scripts/resolve-python.sh"
}

# A working interpreter of Python 3.<minor>: the version probe (`-c <code> <min-minor>`, min-minor
# is always the last argument) succeeds iff <minor> >= min-minor; any other call echoes
# "<name> <args>" so a test can see which candidate ran and with which arguments.
fake_python() {
  mock_cmd_with_logic "$1" '
    if [[ " $* " == *" -c "* ]]; then
      [ '"$2"' -ge "${@: -1}" ]
      exit $?
    fi
    echo "'"$1"' $*"
  '
}

# An interpreter that never reports Python 3, like a leftover Python 2.
old_python() {
  mock_cmd_with_logic "$1" '
    if [[ " $* " == *" -c "* ]]; then exit 1; fi
    echo "'"$1"' $*"
  '
}

# The Windows Store alias: on PATH, but running it only opens the Store.
store_alias() {
  mock_cmd_with_logic "$1" 'exit 9009'
}

@test "picks python3 when it is Python 3" {
  fake_python python3 12
  fake_python python 12
  fake_python py 12
  resolve_python
  [ "${PYTHON[*]}" = "python3" ]
}

@test "skips a Microsoft Store python3 alias" {
  store_alias python3
  fake_python python 12
  fake_python py 12
  resolve_python
  [ "${PYTHON[*]}" = "python" ]
}

@test "skips a Python 2 python and falls back to py -3" {
  store_alias python3
  old_python python
  fake_python py 12
  resolve_python
  [ "${PYTHON[*]}" = "py -3" ]
}

@test "honours the minimum minor version" {
  fake_python python3 8
  fake_python python 12
  fake_python py 12
  resolve_python 11
  [ "${PYTHON[*]}" = "python" ]
}

@test "fails with the list of tried names when no interpreter qualifies" {
  store_alias python3
  old_python python
  fake_python py 8
  run resolve_python 11
  [ "$status" -eq 1 ]
  [[ "$output" == *"python3, python, py -3"* ]]
}

@test "the PYTHON array runs the interpreter with its own arguments" {
  store_alias python3
  old_python python
  fake_python py 12
  resolve_python
  run "${PYTHON[@]}" -m unittest
  [ "$status" -eq 0 ]
  [ "$output" = "py -3 -m unittest" ]
}
