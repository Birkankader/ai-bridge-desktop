#!/usr/bin/env bash
# Tests of the secret key scan that .claude/skills/precheck/SKILL.md (check 9) has the reader run before a
# release. The snippet is taken out of that file and run, as it is written there, in temporary git
# repositories with planted keys: nothing here tests a copy that could drift from the skill. The markers are
# built when the tests run, so this file does not contain them either (the scan reads this file too).
# Run: bash ./scripts/build.sh script-test
#
# The notes shellcheck makes at info level are how this file is written: `bash -c '...'` with the program in
# single quotes, and the git / node stand-ins that are defined to be exported to the scan, not called here.
# shellcheck disable=SC2016,SC2329
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
# shellcheck source=scripts/resolve-python.sh
source "$REPO/scripts/resolve-python.sh"
resolve_python || exit 1
if ! command -v node >/dev/null 2>&1; then
  echo "key-scan.test.sh: node is not on PATH (the scan and these tests use it)." >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
# git reads no configuration of the user's here.
export GIT_CONFIG_GLOBAL="$TMP/empty.gitconfig" GIT_CONFIG_NOSYSTEM=1
: > "$GIT_CONFIG_GLOBAL"

FAILURES=0
PASSED=0
fail() { echo "  FAIL: $*" >&2; FAILURES=$((FAILURES + 1)); }
pass() { PASSED=$((PASSED + 1)); }
check() { # check <description> <command...>
  local description="$1"
  shift
  if "$@"; then pass; else fail "$description"; fi
}
contains() { [[ "$1" == *"$2"* ]]; }
not_contains() { [[ "$1" != *"$2"* ]]; }

# The scan: the first ```bash block of the skill that runs `git grep --untracked`, without the indent of
# the list item it sits in.
SKILL="$REPO/.claude/skills/precheck/SKILL.md"
SCAN="$TMP/scan.sh"
"${PYTHON[@]}" - "$SKILL" "$SCAN" <<'PY' || exit 1
import re
import sys
import textwrap

text = open(sys.argv[1], encoding='utf-8').read()
blocks = [textwrap.dedent(body) for _, body in re.findall(r'^( *)```bash\n(.*?)^\1```$', text, re.S | re.M) if 'git grep --untracked' in body]
if len(blocks) != 1:
    print(f'expected one scan snippet in {sys.argv[1]}, found {len(blocks)}', file=sys.stderr)
    sys.exit(1)
with open(sys.argv[2], 'wb') as out:
    out.write(blocks[0].encode('utf-8'))
PY

# marker <tool>: the first line of a secret key file.
marker() { printf 'untrusted comment: %s encrypted secret key' "$1"; }
# key_file <tool>: a made-up secret key file (the marker line and a line of key material).
key_file() { printf '%s\nRWRTY0Iy%s\n' "$(marker "$1")" "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"; }
# utf16le <text>: the text as Windows PowerShell's > writes it, with the byte order mark.
utf16le() {
  node -e 'process.stdout.write(Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(process.argv[1], "utf16le")]))' -- "$1"
}

# new_repo <name>: a repository with two harmless files, one tracked and one not; its path is in $R.
new_repo() {
  R="$TMP/repo-$1"
  mkdir -p "$R"
  git -C "$R" init -q -b main
  echo "tracked" > "$R/tracked.txt"
  git -C "$R" add tracked.txt
  echo "untracked" > "$R/untracked.txt"
}
# run_scan [function to define first]: the scan, run in $R; the output (both streams) is in $OUT.
run_scan() {
  OUT="$(cd "$R" && bash "$SCAN" 2>&1)"
}

echo "-- a tree without a key passes, and its controls find"
new_repo clean
run_scan
check "the scan prints PASS" contains "$OUT" "PASS: no secret key marker in 2 tracked and untracked files"
check "the raw control finds" contains "$OUT" "control, raw: found"
check "the base64 control finds" contains "$OUT" "control, base64: found"
check "the UTF-16LE control finds" contains "$OUT" "control, UTF-16LE: found"
check "no FAIL" not_contains "$OUT" "FAIL"
check "the scan leaves nothing in the repository" test "$(git -C "$R" status --porcelain | wc -l | tr -d ' ')" -eq 2

echo "-- a planted key is found, in every form, tracked or not"
for TOOL in rsign minisign; do
  new_repo "raw-$TOOL"
  key_file "$TOOL" > "$R/planted.key"
  run_scan
  check "a $TOOL key file (untracked) fails the scan" contains "$OUT" "FAIL: the files above hold a secret key marker"
  check "... naming the file" contains "$OUT" "planted.key"
  check "... and not printing the key" not_contains "$OUT" "RWRTY0Iy"

  new_repo "raw-tracked-$TOOL"
  key_file "$TOOL" > "$R/planted.key"
  git -C "$R" add planted.key
  run_scan
  check "... tracked too" contains "$OUT" "FAIL: the files above hold a secret key marker"

  new_repo "b64-$TOOL"
  key_file "$TOOL" | base64 | tr -d '\n' > "$R/TAURI_SIGNING_PRIVATE_KEY.txt"
  run_scan
  check "the base64 text of a $TOOL key (what TAURI_SIGNING_PRIVATE_KEY holds) fails the scan" contains "$OUT" "FAIL: the files above hold a secret key marker"
  check "... naming the file" contains "$OUT" "TAURI_SIGNING_PRIVATE_KEY.txt"

  new_repo "utf16-$TOOL"
  utf16le "$(key_file "$TOOL")" > "$R/key from powershell.txt"
  run_scan
  check "a $TOOL key saved as UTF-16LE (Windows PowerShell) fails the scan" contains "$OUT" "FAIL: the files above hold a secret key marker"
  check "... naming the file, whatever its name" contains "$OUT" "key from powershell.txt"

  new_repo "utf16-b64-$TOOL"
  utf16le "$(key_file "$TOOL" | base64 | tr -d '\n')" > "$R/env.txt"
  git -C "$R" add env.txt
  run_scan
  check "the base64 text of a $TOOL key saved as UTF-16LE (tracked) fails the scan" contains "$OUT" "FAIL: the files above hold a secret key marker"
  check "... naming the file" contains "$OUT" "env.txt"
done

echo "-- a UTF-16LE key is the one git grep alone cannot see"
new_repo utf16-only
utf16le "$(key_file rsign)" > "$R/key.txt"
GREP_PATTERNS="$TMP/grep-patterns"
printf '%s\n' "$(marker rsign)" > "$GREP_PATTERNS"
check "git grep does not find it (the node pass is what does)" bash -c '! git -C "$0" grep --untracked -a -l -F -f "$1" -- . >/dev/null' "$R" "$GREP_PATTERNS"
run_scan
check "the scan finds it" contains "$OUT" "key.txt"

echo "-- a tracked file that is gone from the work tree is not an error"
new_repo deleted
rm "$R/tracked.txt"
run_scan
check "the scan still passes" contains "$OUT" "PASS"
check "... without an error" not_contains "$OUT" "could not finish"

echo "-- an error is not a PASS"
new_repo grep-fails
# A git that fails for `grep` only, as git does for a bad pattern file or a repository it cannot read.
OUT="$(
  git() { if [[ "$1" == grep ]]; then return 128; fi; command git "$@"; }
  export -f git
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a git grep that fails (exit 128) is a FAIL" contains "$OUT" "FAIL: the scan could not finish"
check "... saying which command failed" contains "$OUT" "git grep 128"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo grep-exit-2
OUT="$(
  git() { if [[ "$1" == grep ]]; then return 2; fi; command git "$@"; }
  export -f git
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a git grep that exits 2 is a FAIL too" contains "$OUT" "git grep 2"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo grep-exit-1
OUT="$(
  git() { if [[ "$1" == grep ]]; then return 1; fi; command git "$@"; }
  export -f git
  cd "$R" && bash "$SCAN" 2>&1
)"
check "only exit 1 of git grep means no hit" contains "$OUT" "PASS"

new_repo node-fails
# A node that fails the scan of the tree (the controls run in another folder and still work).
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then return 2; fi; command node "$@"; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a node scan that fails is a FAIL" contains "$OUT" "FAIL: the scan could not finish"
check "... saying so" contains "$OUT" "node 2"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo corrupt-index
printf 'this is not an index' > "$R/.git/index"
run_scan
check "a repository git cannot read is a FAIL" contains "$OUT" "FAIL"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo no-node
OUT="$(
  node() { return 127; }
  export -f node
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a node that cannot run is a FAIL, not a PASS" contains "$OUT" "FAIL"
check "... and not a PASS" not_contains "$OUT" "PASS"

echo "-- a node that crashes on the tree is not a 'no hit' (an uncaught exception exits with status 1)"
# The tree scan is the only node that runs in $R; the controls run in another folder and still work. A UTF-16LE
# key is planted: the only hit there is, and the one a crashed node must not turn into a PASS.
new_repo node-crashes
utf16le "$(key_file rsign)" > "$R/key.txt"
# A node that dies at once, as it does for any crash that is not the scan's own (the R7d validation's shim).
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then command node -e 'throw new Error("simulated crash")' 2>/dev/null; else command node "$@"; fi; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a node that crashes on the scan of the tree, with a UTF-16LE key planted, is a FAIL" contains "$OUT" "FAIL: the scan could not finish"
check "... saying node failed" contains "$OUT" "node 2"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo node-exits-1
utf16le "$(key_file rsign)" > "$R/key.txt"
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then return 1; else command node "$@"; fi; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a node that exits with status 1 is not a 'no hit' either" contains "$OUT" "FAIL: the scan could not finish"
check "... and not a PASS" not_contains "$OUT" "PASS"

echo "-- only the verdict line, with exit status 0, is a verdict: node's own exit status 10, or no output at all, is not a 'no hit' (INFO-B)"
# Node exits with status 10 for its own "Internal JavaScript Run-Time Failure". The scan used to say "no hit" with
# exit status 10, so a node that failed that way on the scan of the tree read as a PASS. A UTF-16LE key is planted:
# the only hit there is, which a node that gives no verdict must not turn into a PASS. The tree scan is the only node
# that runs in $R; the controls run in another folder and still work.
new_repo node-exits-10
utf16le "$(key_file rsign)" > "$R/key.txt"
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then return 10; else command node "$@"; fi; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a node that exits with status 10 on the scan of the tree, with a UTF-16LE key planted, is a FAIL" contains "$OUT" "FAIL: the scan could not finish"
check "... saying node 10" contains "$OUT" "node 10"
check "... and that it gave no verdict" contains "$OUT" "the UTF-16LE scan gave no verdict (node exited with status 10 and printed nothing)"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo node-silent
utf16le "$(key_file rsign)" > "$R/key.txt"
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then return 0; else command node "$@"; fi; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a node that prints nothing and exits 0, with a UTF-16LE key planted, is a FAIL" contains "$OUT" "FAIL: the scan could not finish"
check "... saying it gave no verdict" contains "$OUT" "gave no verdict (node exited with status 0 and printed nothing)"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo node-real-exit-10
utf16le "$(key_file rsign)" > "$R/key.txt"
# A real node program that ends with exit status 10 (what the validation of R7e used to show the old protocol reading as a PASS).
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then command node -e 'process.exitCode = 10'; else command node "$@"; fi; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a real node that ends with exit status 10 is a FAIL as well" contains "$OUT" "FAIL: the scan could not finish"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo node-verdict-with-status
utf16le "$(key_file rsign)" > "$R/key.txt"
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then echo "KEYSCAN none"; return 10; else command node "$@"; fi; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a verdict line with an exit status other than 0 is no verdict" contains "$OUT" "FAIL: the scan could not finish"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo node-verdict-and-noise
utf16le "$(key_file rsign)" > "$R/key.txt"
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then printf 'KEYSCAN none\nsomething else\n'; else command node "$@"; fi; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "a verdict line followed by other output is no verdict" contains "$OUT" "FAIL: the scan could not finish"
check "... saying it printed something other than a verdict line" contains "$OUT" "printed something other than a verdict line"
check "... and not a PASS" not_contains "$OUT" "PASS"

new_repo node-verdict-hit
OUT="$(
  repo_dir="$(cd "$R" && pwd)"
  node() { if [[ "$PWD" == "$repo_dir" ]]; then echo "KEYSCAN hit"; else command node "$@"; fi; }
  export -f node
  export repo_dir
  cd "$R" && bash "$SCAN" 2>&1
)"
check "the verdict line 'KEYSCAN hit' with exit status 0 is a hit (the protocol the shims above leave)" contains "$OUT" "FAIL: the files above hold a secret key marker"

# The crash is inside the scan's own program: a node that is given a preload making the read of one of the
# program's two input files (the patterns, then the list of names) throw. The program must exit with status 2 and say so.
CRASH_JS="$TMP/crash-on-read.js"
cat > "$CRASH_JS" <<'JS'
const fs = require("fs");
const readFileSync = fs.readFileSync;
fs.readFileSync = function (file, ...rest) {
  if (file === process.argv[Number(process.env.CRASH_ON_ARG)]) throw new Error("simulated crash reading " + file);
  return readFileSync.call(this, file, ...rest);
};
JS
for CRASH_ARG in 1 2; do
  new_repo "node-throws-$CRASH_ARG"
  utf16le "$(key_file rsign)" > "$R/key.txt"
  OUT="$(
    repo_dir="$(cd "$R" && pwd)"
    node() { if [[ "$PWD" == "$repo_dir" ]]; then CRASH_ON_ARG="$CRASH_ARG" command node --require "$CRASH_JS" "$@"; else command node "$@"; fi; }
    export -f node
    export repo_dir CRASH_JS CRASH_ARG
    cd "$R" && bash "$SCAN" 2>&1
  )"
  check "an exception in the scan's program (reading its input file $CRASH_ARG) is a FAIL" contains "$OUT" "FAIL: the scan could not finish"
  check "... the program exits with status 2" contains "$OUT" "node 2"
  check "... and says it crashed" contains "$OUT" "the UTF-16LE scan crashed"
  check "... and not a PASS" not_contains "$OUT" "PASS"
done

echo "-- this tree"
# Only in a checkout of the repository: the unpacked source zip has no .git.
if [[ "$(git -C "$REPO" rev-parse --show-toplevel 2>/dev/null)" -ef "$REPO" ]]; then
  OUT="$(cd "$REPO" && bash "$SCAN" 2>&1)"
  check "the tree, this file and the skill included, holds no secret key marker" contains "$OUT" "PASS: no secret key marker in "
  check "... and the controls found" contains "$OUT" "control, UTF-16LE: found"
else
  echo "   (not a git checkout, skipped)"
fi

echo
echo "key-scan tests: $PASSED passed, $FAILURES failed"
[[ "$FAILURES" -eq 0 ]]
