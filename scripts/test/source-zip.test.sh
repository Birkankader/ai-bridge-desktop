#!/usr/bin/env bash
# Tests of the self-check of `source-zip` (scripts/build.sh): the archive must be able to run its own
# build.sh. The first release archive could not: build.sh sources scripts/release-desktop.sh and
# script-test runs scripts/test/*.test.sh, and .gitignore (scripts/ is a whitelist) kept both out of
# the zip. Here a copy of the real build scripts is packed in a temporary git repository, with and
# without an ignore rule that hides one of them, and the real `source-zip` runs on it. Nothing is
# built, installed or sent anywhere. Run: bash ./scripts/build.sh script-test
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
# shellcheck source=scripts/resolve-python.sh
source "$REPO/scripts/resolve-python.sh"
resolve_python || exit 1

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
# git reads no configuration of the user's here (an ignore file of theirs would change what is packed).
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

# A repository holding a copy of the build scripts and what source-zip reads (the version of
# desktop/Cargo.toml), nothing committed: source-zip packs files that git does not ignore, tracked
# or not. $2 is the content of its .gitignore. It also holds two files that no script names but the
# build needs (webview/package.json, and the updater example that release-desktop.test.sh reads).
new_repo() { # new_repo <name> <.gitignore text>
  local root="$TMP/$1"
  mkdir -p "$root/scripts/test" "$root/desktop/src-tauri" "$root/webview"
  cp "$REPO/scripts/build.sh" "$REPO/scripts/resolve-python.sh" "$REPO/scripts/release-desktop.sh" \
    "$REPO/scripts/release-office-server.sh" "$REPO/scripts/plugin-pack.sh" "$root/scripts/"
  cp "$REPO/clear-cache.sh" "$root/clear-cache.sh"
  printf '#!/usr/bin/env bash\nexit 0\n' > "$root/scripts/test/alpha.test.sh"
  printf '#!/usr/bin/env bash\nexit 0\n' > "$root/scripts/test/beta.test.sh"
  printf '[workspace.package]\nversion = "9.9.9"\n' > "$root/desktop/Cargo.toml"
  printf '{ "name": "webview", "version": "9.9.9" }\n' > "$root/webview/package.json"
  printf '{ "plugins": { "updater": {} } }\n' > "$root/desktop/src-tauri/tauri.updater.conf.json.example"
  printf '%s\n' "$2" > "$root/.gitignore"
  git -C "$root" init -q -b main
  echo "$root"
}

ZIP_REL="dist/ai-bridge-desktop-9.9.9-source.zip"

# Run source-zip in a repository; the output (both streams) is in $OUT and the status in $STATUS.
run_source_zip() {
  OUT="$(cd "$1" && bash ./scripts/build.sh source-zip 2>&1)"
  STATUS=$?
}

zip_names() { # zip_names <zip>: the entry names, one a line
  "${PYTHON[@]}" -c 'import sys, zipfile; print("\n".join(zipfile.ZipFile(sys.argv[1]).namelist()))' "$1"
}

echo "-- a complete archive passes"
GOOD="$(new_repo good 'dist/')"
run_source_zip "$GOOD"
check "source-zip succeeds" test "$STATUS" -eq 0
check "it says the check passed" contains "$OUT" "holds every script its build.sh needs"
check "the zip is left in dist/" test -f "$GOOD/$ZIP_REL"
NAMES="$(zip_names "$GOOD/$ZIP_REL")"
check "the zip holds release-desktop.sh" contains "$NAMES" "ai-bridge-source/scripts/release-desktop.sh"
check "the zip holds the script tests" contains "$NAMES" "ai-bridge-source/scripts/test/beta.test.sh"
check "the zip holds webview/package.json" contains "$NAMES" "ai-bridge-source/webview/package.json"
check "the zip holds the updater example" contains "$NAMES" "ai-bridge-source/desktop/src-tauri/tauri.updater.conf.json.example"
check "the check counts the files it found" contains "$OUT" "holds exactly the "

echo "-- a sourced script that an ignore rule kept out fails and takes the zip with it"
BAD="$(new_repo ignored-release 'dist/
scripts/release-desktop.sh')"
run_source_zip "$BAD"
check "source-zip fails" test "$STATUS" -ne 0
check "it names the missing file and why" contains "$OUT" "scripts/release-desktop.sh (named by scripts/build.sh)"
check "it points at the ignore rules" contains "$OUT" "git check-ignore"
check "the zip is deleted" test ! -e "$BAD/$ZIP_REL"

echo "-- a test script that an ignore rule kept out fails too"
BAD="$(new_repo ignored-test 'dist/
scripts/test/beta.test.sh')"
run_source_zip "$BAD"
check "source-zip fails" test "$STATUS" -ne 0
check "it names the missing script" contains "$OUT" "scripts/test/beta.test.sh (run by script-test)"
check "and not the one that is there" not_contains "$OUT" "alpha.test.sh ("
check "the zip is deleted" test ! -e "$BAD/$ZIP_REL"

echo "-- all the scripts of a test glob are named, not the first missing one"
BAD="$(new_repo ignored-both 'dist/
scripts/test/*.test.sh
scripts/resolve-python.sh')"
run_source_zip "$BAD"
check "source-zip fails" test "$STATUS" -ne 0
check "alpha is named" contains "$OUT" "scripts/test/alpha.test.sh (run by script-test)"
check "beta is named" contains "$OUT" "scripts/test/beta.test.sh (run by script-test)"
# build.sh and plugin-pack.sh both source it; the first script found to name it is said.
check "resolve-python.sh is named" contains "$OUT" "scripts/resolve-python.sh (named by scripts/"

echo "-- every file is there but build.sh does not run in the archive"
# (The good archive with one script replaced: made in a tree whose own scripts work, so source-zip
# itself cannot be what runs the broken one.)
BROKEN="$TMP/broken.zip"
"${PYTHON[@]}" - "$GOOD/$ZIP_REL" "$BROKEN" <<'PY'
import sys
import zipfile

source, target = sys.argv[1:3]
with zipfile.ZipFile(source) as original, zipfile.ZipFile(target, 'w') as copy:
    for item in original.infolist():
        data = original.read(item.filename)
        if item.filename == 'ai-bridge-source/scripts/resolve-python.sh':
            data = b'echo "resolve-python.sh is broken" >&2\nreturn 1\n'
        copy.writestr(item.filename, data)
PY
OUT="$(cd "$GOOD" && bash ./scripts/build.sh source-zip-check "$BROKEN" 2>&1)"
STATUS=$?
check "the check fails" test "$STATUS" -ne 0
check "it says build.sh -h does not work" contains "$OUT" "build.sh -h' does not work"
check "it shows why" contains "$OUT" "resolve-python.sh is broken"
check "the zip is deleted" test ! -e "$BROKEN"

echo "-- the archive must hold every file source-zip packed, not only the scripts that are named"
# without_entry <zip> <name of a file in the archive> <new zip>: the zip with that one file left out.
without_entry() {
  "${PYTHON[@]}" - "$1" "$2" "$3" <<'PY'
import sys
import zipfile

source, drop, target = sys.argv[1:4]
with zipfile.ZipFile(source) as original, zipfile.ZipFile(target, 'w', zipfile.ZIP_DEFLATED) as copy:
    for item in original.infolist():
        if item.filename != 'ai-bridge-source/' + drop:
            copy.writestr(item, original.read(item.filename))
PY
}
for MISSING in webview/package.json desktop/src-tauri/tauri.updater.conf.json.example desktop/Cargo.toml .gitignore; do
  INCOMPLETE="$TMP/without-${MISSING//\//-}.zip"
  without_entry "$GOOD/$ZIP_REL" "$MISSING" "$INCOMPLETE"
  OUT="$(cd "$GOOD" && bash ./scripts/build.sh source-zip-check "$INCOMPLETE" 2>&1)"
  STATUS=$?
  check "a zip without $MISSING fails the check" test "$STATUS" -ne 0
  check "... naming the file and that source-zip packed it" contains "$OUT" "$MISSING (packed by source-zip, absent from the archive)"
  check "... and is deleted" test ! -e "$INCOMPLETE"
done

echo "-- the archive must hold nothing source-zip did not pack"
# with_entry <zip> <entry name> <new zip>: the zip with one more entry. A name that ends in / is a
# directory entry, any other is a file with a few bytes.
with_entry() {
  "${PYTHON[@]}" - "$1" "$2" "$3" <<'PY'
import sys
import zipfile

source, add, target = sys.argv[1:4]
with zipfile.ZipFile(source) as original, zipfile.ZipFile(target, 'w', zipfile.ZIP_DEFLATED) as copy:
    for item in original.infolist():
        copy.writestr(item, original.read(item.filename))
    copy.writestr(add, b'' if add.endswith('/') else b'x')
PY
}
for EXTRA in ai-bridge-source/extra.txt ai-bridge-source/scripts/test/gamma.test.sh ai-bridge-source/webview/node_modules/pkg/index.js stray-outside.txt; do
  PADDED="$TMP/with-${EXTRA//\//-}.zip"
  with_entry "$GOOD/$ZIP_REL" "$EXTRA" "$PADDED"
  OUT="$(cd "$GOOD" && bash ./scripts/build.sh source-zip-check "$PADDED" 2>&1)"
  STATUS=$?
  check "a zip with the extra file $EXTRA fails the check" test "$STATUS" -ne 0
  check "... naming the file and that source-zip did not pack it" contains "$OUT" "$EXTRA (in the archive, not packed by source-zip)"
  check "... and is deleted" test ! -e "$PADDED"
done
PADDED="$TMP/with-empty-dir.zip"
with_entry "$GOOD/$ZIP_REL" "ai-bridge-source/empty-folder/" "$PADDED"
OUT="$(cd "$GOOD" && bash ./scripts/build.sh source-zip-check "$PADDED" 2>&1)"
STATUS=$?
check "a directory entry is not a file entry: a zip with one passes" test "$STATUS" -eq 0
check "... and stays" test -f "$PADDED"
with_entry "$GOOD/$ZIP_REL" "ai-bridge-source/extra.txt" "$TMP/with-one-extra.zip"
with_entry "$TMP/with-one-extra.zip" "stray-outside.txt" "$TMP/with-two-extras.zip"
rm -f "$TMP/with-one-extra.zip"
without_entry "$TMP/with-two-extras.zip" "webview/package.json" "$TMP/with-extras-without-package-json.zip"
PADDED="$TMP/with-two-extras.zip"
OUT="$(cd "$GOOD" && bash ./scripts/build.sh source-zip-check "$PADDED" 2>&1)"
check "every extra file is named, not the first one" contains "$OUT" "stray-outside.txt (in the archive, not packed by source-zip)"
check "... both" contains "$OUT" "ai-bridge-source/extra.txt (in the archive, not packed by source-zip)"
OUT="$(cd "$GOOD" && bash ./scripts/build.sh source-zip-check "$TMP/with-extras-without-package-json.zip" 2>&1)"
check "a zip with a file missing and one too many names both" contains "$OUT" "webview/package.json (packed by source-zip, absent from the archive)"
check "... the extra one as well" contains "$OUT" "stray-outside.txt (in the archive, not packed by source-zip)"

echo "-- what source-zip leaves out is not asked for"
# The same list on both sides: a file that git ignores, and the installs and build outputs that are never
# packed (node_modules, dist/ ...), are not in the zip and the check does not miss them.
LEAN="$(new_repo lean 'dist/
webview/package.json')"
mkdir -p "$LEAN/webview/node_modules/pkg" "$LEAN/desktop/target/debug" "$LEAN/webview/dist"
echo "x" > "$LEAN/webview/node_modules/pkg/index.js"
echo "x" > "$LEAN/desktop/target/debug/app.exe"
echo "x" > "$LEAN/webview/dist/index.html"
run_source_zip "$LEAN"
check "source-zip succeeds" test "$STATUS" -eq 0
NAMES="$(zip_names "$LEAN/$ZIP_REL")"
check "an ignored file is not in the zip" not_contains "$NAMES" "webview/package.json"
check "node_modules is not in the zip" not_contains "$NAMES" "node_modules"
check "desktop/target is not in the zip" not_contains "$NAMES" "desktop/target"
check "webview/dist is not in the zip" not_contains "$NAMES" "webview/dist"
check "the zip still holds the rest" contains "$NAMES" "ai-bridge-source/desktop/Cargo.toml"

echo "-- the organization a build is made for is in the zip, though git ignores it"
# desktop/organization/ (AGENTS.md "Organization builds") is part of the corresponding source of a
# build made with it, so source-zip packs every file of it, and the check finds every one in the zip.
ORG="$(new_repo organization 'dist/
desktop/organization/')"
mkdir -p "$ORG/desktop/organization/agents"
echo "AI_BRIDGE_ORG_GATEWAY=https://gateway.example.com/api/v1/chat/completions" > "$ORG/desktop/organization/organization.env"
printf -- '---\ndescription: Builds the Acme desk.\n---\n# Acme\n' > "$ORG/desktop/organization/agents/acme-build.md"
run_source_zip "$ORG"
check "source-zip succeeds" test "$STATUS" -eq 0
check "its check passed" contains "$OUT" "holds every script its build.sh needs"
NAMES="$(zip_names "$ORG/$ZIP_REL")"
check "the zip holds organization.env" contains "$NAMES" "ai-bridge-source/desktop/organization/organization.env"
check "the zip holds the organization's agents" contains "$NAMES" "ai-bridge-source/desktop/organization/agents/acme-build.md"
check "... once" test "$(grep -c 'desktop/organization/agents/acme-build.md' <<< "$NAMES")" -eq 1

echo "-- AI_BRIDGE_ORGANIZATION=none is a build that carries none, as a release is"
# script-test runs with the environment every command of build.sh gets, so a test script can print it.
# The values this checkout's own desktop/organization/ gave the outer script-test are not the example's.
unset "${!AI_BRIDGE_ORG_@}"
printf 'env | grep -c "^AI_BRIDGE_ORG_"\nexit 0\n' > "$ORG/scripts/test/alpha.test.sh"
cp "$ORG/scripts/test/alpha.test.sh" "$ORG/scripts/test/beta.test.sh"
OUT="$(cd "$ORG" && bash ./scripts/build.sh script-test 2>&1)"
check "with the folder a command gets its values" contains "$OUT" "$(printf 'alpha.test.sh ===\n2')"
OUT="$(cd "$ORG" && AI_BRIDGE_ORG_JIRA_URL=https://jira.example.com AI_BRIDGE_ORGANIZATION=none bash ./scripts/build.sh script-test 2>&1)"
check "with none it gets no value, not even one from the environment" contains "$OUT" "$(printf 'alpha.test.sh ===\n0')"
OUT="$(cd "$ORG" && AI_BRIDGE_ORGANIZATION=none bash ./scripts/build.sh source-zip 2>&1)"
STATUS=$?
check "its source zip is made" test "$STATUS" -eq 0
check "... and holds nothing of the folder" not_contains "$(zip_names "$ORG/$ZIP_REL")" "desktop/organization"

echo "-- source-zip-check on its own"
GOOD2="$(new_repo check-alone 'dist/')"
(cd "$GOOD2" && bash ./scripts/build.sh source-zip >/dev/null 2>&1)
CHECK_OUT="$(cd "$GOOD2" && bash ./scripts/build.sh source-zip-check "$GOOD2/$ZIP_REL" 2>&1)"
check "a good zip passes again" test "$?" -eq 0
check "and stays" test -f "$GOOD2/$ZIP_REL"
not_zip="$TMP/not-a-zip.zip"
echo "this is not a zip" > "$not_zip"
CHECK_OUT="$(cd "$GOOD2" && bash ./scripts/build.sh source-zip-check "$not_zip" 2>&1)"
check "a file that is not a zip fails" test "$?" -ne 0
check "it says so" contains "$CHECK_OUT" "cannot be unpacked"
check "and is deleted" test ! -e "$not_zip"
CHECK_OUT="$(cd "$GOOD2" && bash ./scripts/build.sh source-zip-check "$TMP/no-such.zip" 2>&1)"
check "a missing zip is a usage error" test "$?" -eq 2
check "it prints the usage" contains "$CHECK_OUT" "Usage: bash ./scripts/build.sh source-zip-check <zip>"

echo
echo "source-zip tests: $PASSED passed, $FAILURES failed"
[[ "$FAILURES" -eq 0 ]]
