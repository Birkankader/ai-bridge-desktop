#!/usr/bin/env bash
# Tests of scripts/release-desktop.sh: the updater configuration checks and `release-desktop`,
# against temporary git repositories (one for this repository, one for the website). The two
# functions that run real builds are replaced, so nothing here builds, signs, needs a key or the
# network, and nothing is pushed anywhere. Run: bash ./scripts/build.sh script-test
#
# The notes shellcheck makes at info level are how this file is written: `... && pass || fail` after a
# subshell whose last command is a test, `bash -c '...'` with the program in single quotes, and the key
# variables that are set in the main shell and unset in subshells on purpose.
# shellcheck disable=SC2015,SC2016,SC2030,SC2031
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
# shellcheck source=scripts/resolve-python.sh
source "$REPO/scripts/resolve-python.sh"
# shellcheck source=scripts/release-desktop.sh
source "$REPO/scripts/release-desktop.sh"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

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

git_quiet() { git -c user.name=test -c user.email=test@example.invalid -c commit.gpgsign=false "$@" >/dev/null 2>&1; }

# A repository standing in for this one: an updater config, and nothing untracked.
new_root() {
  local root="$TMP/root-$1"
  mkdir -p "$root/desktop/src-tauri" "$root/dist"
  git -C "$root" init -q -b main
  git -C "$root" config core.autocrlf false
  printf '{ "plugins": { "updater": { "pubkey": "%s", "endpoints": ["https://birkankader.com/apps/ai-bridge/latest.json"], "requireSignedVersion": true } } }\n' \
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IFRFU1QKUldUZXN0S2V5" \
    > "$root/$UPDATER_CONF_REL"
  printf 'dist/\n' > "$root/.gitignore"
  git -C "$root" add -A
  git_quiet -C "$root" commit -m init
  echo "$root"
}

# native_path_length <path>: the number of characters of the path as git is given it: on Windows its C:\... form.
native_path_length() {
  local native
  native="$(cygpath -w "$1" 2>/dev/null)" || native="$1"
  echo "${#native}"
}

# A repository standing in for the website.
new_site() {
  local site="$TMP/site-$1"
  mkdir -p "$site"
  git -C "$site" init -q -b main
  git -C "$site" config core.autocrlf false
  echo "site" > "$site/README.md"
  git -C "$site" add -A
  git_quiet -C "$site" commit -m init
  echo "$site"
}

# The .sig of a Tauri-signed installer: the base64 (wrapped over several lines, as `base64` writes it) of
# a minisign signature file, whose trusted comment is the text given. The Tauri CLI puts the signed
# version in it as a tab separated field, version:<ver>.
fake_sig() { # fake_sig <trusted comment>
  printf 'untrusted comment: signature from tauri secret key\nRUQfakeSignatureLineAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\ntrusted comment: %s\nfakeGlobalSignatureLineAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==\n' "$1" | base64
}
good_comment() { # good_comment <version>: what the Tauri CLI writes
  printf 'timestamp:1700000000\tfile:ai-bridge-desktop-%s-windows-x64-setup.exe\tversion:%s' "$1" "$1"
}

BUILD_CALLS=0
ZIP_CALLS=0
# The stand-ins for the two real builds. They leave what the real ones leave in dist/. FAKE_SIGN=0
# leaves no .sig; FAKE_SIG_COMMENT is the trusted comment of the .sig (by default it signs the version).
release_desktop_build() {
  BUILD_CALLS=$((BUILD_CALLS + 1))
  echo "installer bytes" > "$1/dist/ai-bridge-desktop-$FAKE_VERSION-windows-${FAKE_ARCH:-x64}-setup.exe"
  if [[ "${FAKE_SIGN:-1}" == 1 ]]; then
    fake_sig "${FAKE_SIG_COMMENT-$(good_comment "$FAKE_VERSION")}" > "$1/dist/ai-bridge-desktop-$FAKE_VERSION-windows-${FAKE_ARCH:-x64}-setup.exe.sig"
  fi
}
release_desktop_source_zip() {
  ZIP_CALLS=$((ZIP_CALLS + 1))
  echo "zip bytes" > "$1/dist/ai-bridge-desktop-$FAKE_VERSION-source.zip"
}
FAKE_VERSION="0.13.0"

NOTES="$TMP/notes.md"
printf 'Faster start.\n\nFixes "quotes" and \\ backslashes.\n' > "$NOTES"

# run_release <root> <site> [args...]: output (both streams) in $OUT, status in $STATUS.
run_release() {
  local root="$1" site="$2"
  shift 2
  BUILD_CALLS=0
  ZIP_CALLS=0
  # Not in a $(...): the stand-in builds count their calls in this shell.
  release_desktop "$root" "$FAKE_VERSION" "$site" "$@" > "$TMP/release.out" 2>&1
  STATUS=$?
  OUT="$(cat "$TMP/release.out")"
}

echo "--- updater configuration checks"
CONF="$TMP/conf.json"
printf '{"plugins":{"updater":{"pubkey":"dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEFCQ0RFRg==","endpoints":["https://x.example/l.json"],"requireSignedVersion":true}}}' > "$CONF"
check "a real-looking public key with requireSignedVersion on is accepted" updater_conf_check "$CONF"
printf '{"plugins":{"updater":{"pubkey":"dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEFCQ0RFRg==","endpoints":["https://x.example/l.json"]}}}' > "$CONF"
OUT="$(updater_conf_check "$CONF" 2>&1)"
STATUS=$?
check "a config without requireSignedVersion is refused (a downgrade could be served)" test "$STATUS" -ne 0
check "... naming the key and the example" contains "$OUT" 'requireSignedVersion'
printf '{"plugins":{"updater":{"pubkey":"dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEFCQ0RFRg==","endpoints":["https://x.example/l.json"],"requireSignedVersion":false}}}' > "$CONF"
check "a config that switches requireSignedVersion off is refused" bash -c '! (source "$0"; updater_conf_check "$1") 2>/dev/null' "$REPO/scripts/release-desktop.sh" "$CONF"
printf '{"plugins":{"updater":{"pubkey":"dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEFCQ0RFRg==","endpoints":["https://x.example/l.json"],"requireSignedVersion": true}}}' > "$CONF"
check "requireSignedVersion with a space before true is accepted" updater_conf_check "$CONF"
printf '{"plugins":{"updater":{"endpoints":["https://x.example/l.json"]}}}' > "$CONF"
check "a file without a public key is refused" bash -c '! (source "$0"; updater_conf_check "$1") 2>/dev/null' "$REPO/scripts/release-desktop.sh" "$CONF"
cp "$REPO/desktop/src-tauri/tauri.updater.conf.json.example" "$CONF"
OUT="$(updater_conf_check "$CONF" 2>&1)"
STATUS=$?
check "the example file, copied as it is, is refused" test "$STATUS" -ne 0
check "... and the message says how to make the key" contains "$OUT" "tauri signer generate"
check "the example names the feed the release script writes" grep -q "\"$RELEASE_DESKTOP_BASE_URL/latest.json\"" "$CONF"
check "the example switches requireSignedVersion on, so a copy with only the key pasted in passes the check" grep -Eq '"requireSignedVersion"[[:space:]]*:[[:space:]]*true' "$CONF"
check "the example holds no createUpdaterArtifacts (desktop-build adds it for a signing build only)" bash -c '! grep -q createUpdaterArtifacts "$0"' "$CONF"

echo "--- requireSignedVersion is read from plugins.updater, not found anywhere in the file"
KEY="dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEFCQ0RFRg=="
refused() { bash -c '! (source "$0"; updater_conf_check "$1") 2>/dev/null' "$REPO/scripts/release-desktop.sh" "$1"; }
cat > "$CONF" <<EOF
{"plugins":{"updater":{"pubkey":"$KEY","endpoints":["https://x.example/l.json"]}},"requireSignedVersion":true}
EOF
check "the key at the top level of the file does nothing, so it is refused" refused "$CONF"
cat > "$CONF" <<EOF
{"plugins":{"updater":{"pubkey":"$KEY","endpoints":["https://x.example/l.json"]},"other":{"requireSignedVersion":true}}}
EOF
check "... in another plugin's section" refused "$CONF"
cat > "$CONF" <<EOF
{"plugins":{"updater":{"pubkey":"$KEY","endpoints":["https://x.example/l.json"],"windows":{"requireSignedVersion":true}}}}
EOF
check "... in a nested section of the updater's" refused "$CONF"
cat > "$CONF" <<'EOF'
{"plugins":{"updater":{"pubkey":"dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEFCQ0RFRg==","endpoints":["https://x.example/?a=\"requireSignedVersion\": true"]}}}
EOF
check "... inside a string" refused "$CONF"
cat > "$CONF" <<EOF
{"plugins":{"updater":{"pubkey":"$KEY","endpoints":["https://x.example/l.json"],"requireSignedVersion":"true"}}}
EOF
check "the text \"true\" is not true" refused "$CONF"
cat > "$CONF" <<EOF
{"plugins":{"updater":{"pubkey":"$KEY","endpoints":["https://x.example/l.json"],"requireSignedVersion":1}}}
EOF
check "... nor is 1" refused "$CONF"
cat > "$CONF" <<EOF
{ "plugins": { "updater": { "pubkey": "$KEY", "requireSignedVersion": false } },
  "requireSignedVersion": true }
EOF
check "false under plugins.updater with a true elsewhere is refused" refused "$CONF"
printf '{"plugins": {"updater": {"pubkey": "%s", "requireSignedVersion": true,}}}\n' "$KEY" > "$CONF"
OUT="$(updater_conf_check "$CONF" 2>&1)"
STATUS=$?
check "a file that is not JSON is refused, even with the text in it" test "$STATUS" -ne 0
check "... saying it is not valid JSON" contains "$OUT" "not valid JSON"
cat > "$CONF" <<EOF
{
  "plugins": {
    "updater": {
      "pubkey": "$KEY",
      "endpoints": ["https://x.example/l.json"],
      "requireSignedVersion"
        :
          true
    }
  }
}
EOF
check "the key under plugins.updater is accepted however the JSON is laid out" updater_conf_check "$CONF"

echo "--- signing key detection"
(
  unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PATH
  ! updater_signing_key_present
) && pass || fail "no key variable means no signing key"
(
  unset TAURI_SIGNING_PRIVATE_KEY_PATH
  export TAURI_SIGNING_PRIVATE_KEY="not-a-real-key"
  updater_signing_key_present
) && pass || fail "TAURI_SIGNING_PRIVATE_KEY counts"
(
  unset TAURI_SIGNING_PRIVATE_KEY
  export TAURI_SIGNING_PRIVATE_KEY_PATH="/nowhere/key"
  ! updater_signing_key_present
) && pass || fail "TAURI_SIGNING_PRIVATE_KEY_PATH alone does not count (tauri build does not read it)"

echo "--- the .sig carries the version (a stub .sig: base64 of a minisign signature file)"
SIGF="$TMP/stub.sig"
sig_check() { release_desktop_sig_check "$SIGF" 0.13.0 >"$TMP/sig-check.out" 2>&1; SIG_STATUS=$?; SIG_OUT="$(cat "$TMP/sig-check.out")"; }
fake_sig "$(good_comment 0.13.0)" > "$SIGF"
sig_check
check "a signature whose signed comment has version:<ver> passes" test "$SIG_STATUS" -eq 0
fake_sig "$(printf 'timestamp:1700000000\tfile:setup.exe')" > "$SIGF"
sig_check
check "a signature without a version field is refused" test "$SIG_STATUS" -ne 0
check "... saying it carries none" contains "$SIG_OUT" "carries no version:0.13.0"
check "... and why it matters" contains "$SIG_OUT" "requireSignedVersion"
fake_sig "$(good_comment 0.12.0)" > "$SIGF"
sig_check
check "a signature of another version is refused" test "$SIG_STATUS" -ne 0
check "... saying which version it carries" contains "$SIG_OUT" "carries version:0.12.0, not version:0.13.0"
fake_sig "$(printf 'timestamp:1700000000\tfile:app-version:0.13.0.exe')" > "$SIGF"
sig_check
check "a field that merely ends in version:<ver> does not count" test "$SIG_STATUS" -ne 0
fake_sig "$(printf 'timestamp:1700000000\tversion:0.13.01')" > "$SIGF"
sig_check
check "a longer version does not count" test "$SIG_STATUS" -ne 0
fake_sig "$(printf 'timestamp:1700000000 version:0.13.0')" > "$SIGF"
sig_check
check "a version that is not its own tab separated field does not count" test "$SIG_STATUS" -ne 0
fake_sig "$(printf 'timestamp:1700000000\tversion:0.12.0\tversion:0.13.0')" > "$SIGF"
sig_check
check "a signed comment with two version fields, the first for another release, is refused (I3)" test "$SIG_STATUS" -ne 0
check "... saying there are two and must be exactly one" contains "$SIG_OUT" "carries 2 version fields (version:0.12.0, version:0.13.0), and must carry exactly one, version:0.13.0"
fake_sig "$(printf 'timestamp:1700000000\tversion:0.13.0\tversion:0.12.0')" > "$SIGF"
sig_check
check "... and so is one whose first field is the right one" test "$SIG_STATUS" -ne 0
fake_sig "$(printf 'timestamp:1700000000\tversion:0.13.0\tversion:0.13.0')" > "$SIGF"
sig_check
check "... and so are two fields that both say the version" test "$SIG_STATUS" -ne 0
printf 'untrusted comment: version:0.13.0\nRUQ\n' | base64 > "$SIGF"
sig_check
check "a version in the untrusted comment does not count (only the signed one does)" test "$SIG_STATUS" -ne 0
check "... a signature with no trusted comment is not a signature" contains "$SIG_OUT" "cannot be a Tauri signature"
printf 'this is not base64 !!!' > "$SIGF"
sig_check
check "text that is not base64 is refused" test "$SIG_STATUS" -ne 0
check "... saying so" contains "$SIG_OUT" "not base64"
: > "$SIGF"
sig_check
check "an empty .sig is refused" test "$SIG_STATUS" -ne 0

echo "--- refusals (nothing is built)"
export TAURI_SIGNING_PRIVATE_KEY="SECRET-KEY-MATERIAL-DO-NOT-PRINT"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="SECRET-PASSWORD-DO-NOT-PRINT"
unset TAURI_SIGNING_PRIVATE_KEY_PATH

ROOT1="$(new_root 1)"
SITE1="$(new_site 1)"

run_release "$ROOT1" "$SITE1"
check "no --notes is refused" test "$STATUS" -ne 0
run_release "$ROOT1" "$SITE1" --notes "$TMP/no-such-notes.md"
check "a missing notes file is refused" test "$STATUS" -ne 0
: > "$TMP/empty.md"
run_release "$ROOT1" "$SITE1" --notes "$TMP/empty.md"
check "an empty notes file is refused" test "$STATUS" -ne 0

run_release "$ROOT1" "$TMP/not-there" --notes "$NOTES"
check "a website path that does not exist is refused" test "$STATUS" -ne 0
mkdir -p "$TMP/plain-folder"
run_release "$ROOT1" "$TMP/plain-folder" --notes "$NOTES"
check "a folder that is not a git checkout is refused" test "$STATUS" -ne 0
check "... without building" test "$BUILD_CALLS" -eq 0

SITE_DIRTY="$(new_site dirty)"
echo "edit" >> "$SITE_DIRTY/README.md"
run_release "$ROOT1" "$SITE_DIRTY" --notes "$NOTES"
check "a website with a modified file is refused" test "$STATUS" -ne 0
check "... naming the problem" contains "$OUT" "uncommitted changes"
check "... without building" test "$BUILD_CALLS" -eq 0
SITE_UNTRACKED="$(new_site untracked)"
echo "new" > "$SITE_UNTRACKED/new-file.txt"
run_release "$ROOT1" "$SITE_UNTRACKED" --notes "$NOTES"
check "a website with an untracked file is refused" test "$STATUS" -ne 0
check "... without building" test "$BUILD_CALLS" -eq 0

ROOT_UNTRACKED="$(new_root untracked)"
echo "x" > "$ROOT_UNTRACKED/stray-file.txt"
run_release "$ROOT_UNTRACKED" "$SITE1" --notes "$NOTES"
check "untracked files in this repository are refused" test "$STATUS" -ne 0
check "... listing them" contains "$OUT" "stray-file.txt"
check "... without building" test "$BUILD_CALLS" -eq 0
check "... and the website is untouched" test -z "$(git -C "$SITE1" status --porcelain)"

(
  unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PATH
  run_release "$ROOT1" "$SITE1" --notes "$NOTES"
  [[ "$STATUS" -ne 0 ]] && contains "$OUT" "TAURI_SIGNING_PRIVATE_KEY" && [[ "$BUILD_CALLS" -eq 0 ]]
) && pass || fail "no signing key is refused, without building"

ROOT_NOCONF="$(new_root noconf)"
git -C "$ROOT_NOCONF" rm -q --cached "$UPDATER_CONF_REL"
rm -f "$ROOT_NOCONF/$UPDATER_CONF_REL"
git_quiet -C "$ROOT_NOCONF" commit -m "no config"
run_release "$ROOT_NOCONF" "$SITE1" --notes "$NOTES"
check "no tauri.updater.conf.json is refused" test "$STATUS" -ne 0
check "... pointing at the example" contains "$OUT" "tauri.updater.conf.json.example"
check "... without building" test "$BUILD_CALLS" -eq 0

ROOT_PLACEHOLDER="$(new_root placeholder)"
cp "$REPO/desktop/src-tauri/tauri.updater.conf.json.example" "$ROOT_PLACEHOLDER/$UPDATER_CONF_REL"
git -C "$ROOT_PLACEHOLDER" add -A
git_quiet -C "$ROOT_PLACEHOLDER" commit -m "placeholder key"
run_release "$ROOT_PLACEHOLDER" "$SITE1" --notes "$NOTES"
check "a config whose key is still the placeholder is refused" test "$STATUS" -ne 0
check "... without building" test "$BUILD_CALLS" -eq 0

run_release "$ROOT1" "$SITE1" --notes "$NOTES" --no-such-option
check "an unknown option is refused" test "$STATUS" -ne 0

echo "--- publishing is refused on a website that is not the right one (the preflight only)"
release_desktop_publish_preflight "$SITE1" >/dev/null 2>&1
check "a website without the right origin cannot be published to" test "$?" -ne 0

echo "--- a release (nothing is committed)"
ROOT2="$(new_root 2)"
SITE2="$(new_site 2)"
HEAD_BEFORE="$(git -C "$SITE2" rev-parse HEAD)"
run_release "$ROOT2" "$SITE2" --notes "$NOTES"
check "a release succeeds" test "$STATUS" -eq 0
check "... built once and zipped once" test "$BUILD_CALLS-$ZIP_CALLS" = "1-1"

RELEASE_DIR="$SITE2/$RELEASE_DESKTOP_SITE_DIR"
SETUP="ai-bridge-desktop-$FAKE_VERSION-windows-x64-setup.exe"
check "the setup is in <website>/public/apps/ai-bridge/<ver>/" test -f "$RELEASE_DIR/$FAKE_VERSION/$SETUP"
check "the .sig is next to it" test -f "$RELEASE_DIR/$FAKE_VERSION/$SETUP.sig"
check "the source zip is next to it" test -f "$RELEASE_DIR/$FAKE_VERSION/ai-bridge-desktop-$FAKE_VERSION-source.zip"
check "latest.json is in <website>/public/apps/ai-bridge/" test -f "$RELEASE_DIR/latest.json"
check "nothing else was written there" test "$(find "$RELEASE_DIR" -type f | wc -l | tr -d ' ')" -eq 4

FEED_CHECK='
import json, re, sys
feed = json.load(open(sys.argv[1], encoding="utf-8"))
assert sorted(feed) == ["notes", "platforms", "pub_date", "version"], sorted(feed)
assert feed["version"] == "0.13.0"
assert feed["notes"] == "Faster start.\n\nFixes \"quotes\" and \\ backslashes.", repr(feed["notes"])
assert re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", feed["pub_date"]), feed["pub_date"]
assert list(feed["platforms"]) == ["windows-x86_64"], list(feed["platforms"])
platform = feed["platforms"]["windows-x86_64"]
assert sorted(platform) == ["signature", "url"], sorted(platform)
# the content of the .sig, without its line breaks
assert platform["signature"] == sys.argv[2], platform["signature"]
assert platform["signature"].startswith("dW50cnVzdGVkIGNvbW1lbnQ6"), platform["signature"]
assert platform["url"] == "https://birkankader.com/apps/ai-bridge/0.13.0/ai-bridge-desktop-0.13.0-windows-x64-setup.exe", platform["url"]
'
resolve_python
"${PYTHON[@]}" -c "$FEED_CHECK" "$RELEASE_DIR/latest.json" "$(tr -d '[:space:]' < "$ROOT2/dist/$SETUP.sig")" 2>"$TMP/feed-check.err" && pass \
  || fail "latest.json has the shape Tauri's static feed needs: $(cat "$TMP/feed-check.err")"

check "the setup and its signature are the build's, byte for byte" cmp -s "$RELEASE_DIR/$FAKE_VERSION/$SETUP" "$ROOT2/dist/$SETUP"
check "the prepare run keeps a record of latest.json in dist/, a byte copy" cmp -s "$RELEASE_DIR/latest.json" "$ROOT2/dist/release-$FAKE_VERSION.feed.json"
check "no git state changed: no new commit" test "$(git -C "$SITE2" rev-parse HEAD)" = "$HEAD_BEFORE"
check "... nothing staged" test -z "$(git -C "$SITE2" diff --cached --name-only)"
check "... only the release folder is new" test "$(git -C "$SITE2" status --porcelain)" = "?? public/"
check "it printed what it wrote" contains "$OUT" "latest.json"
check "... and that nothing was published" contains "$OUT" "Production has not changed"
check "the key and its password are never printed" not_contains "$OUT" "SECRET-"

echo "--- the same version again"
git -C "$SITE2" add -A
git_quiet -C "$SITE2" commit -m "release"
run_release "$ROOT2" "$SITE2" --notes "$NOTES"
check "a version that is already in the website is not replaced" test "$STATUS" -ne 0
check "... without building" test "$BUILD_CALLS" -eq 0

echo "--- a build that was not signed, and an architecture the feed has no name for"
ROOT3="$(new_root 3)"
SITE3="$(new_site 3)"
echo "an earlier run's record" > "$ROOT3/dist/release-$FAKE_VERSION.feed.json"
FAKE_SIGN=0 run_release "$ROOT3" "$SITE3" --notes "$NOTES"
check "an installer without a .sig is refused" test "$STATUS" -ne 0
check "... and nothing reaches the website" test -z "$(git -C "$SITE3" status --porcelain)"
check "... and an earlier run's record is not left to be mistaken for this one's" test ! -e "$ROOT3/dist/release-$FAKE_VERSION.feed.json"
FAKE_SIG_COMMENT="$(printf 'timestamp:1700000000\tfile:setup.exe')" run_release "$ROOT3" "$SITE3" --notes "$NOTES"
check "an installer whose .sig does not carry the version is refused" test "$STATUS" -ne 0
check "... saying the signature does not sign the version" contains "$OUT" "does not sign version $FAKE_VERSION"
check "... and nothing reaches the website" test -z "$(git -C "$SITE3" status --porcelain)"
check "... and no record is written" test ! -e "$ROOT3/dist/release-$FAKE_VERSION.feed.json"
FAKE_SIG_COMMENT="$(printf 'timestamp:1700000000\tversion:0.12.0\tversion:0.13.0')" run_release "$ROOT3" "$SITE3" --notes "$NOTES"
check "an installer whose .sig carries two version fields is refused (I3)" test "$STATUS" -ne 0
check "... saying it must carry exactly one" contains "$OUT" "must carry exactly one, version:$FAKE_VERSION"
check "... and nothing reaches the website" test -z "$(git -C "$SITE3" status --porcelain)"
FAKE_SIG_COMMENT="$(good_comment 0.12.0)" run_release "$ROOT3" "$SITE3" --notes "$NOTES"
check "an installer signed for another version is refused" test "$STATUS" -ne 0
check "... saying which version the signature carries" contains "$OUT" "carries version:0.12.0"
check "... and nothing reaches the website" test -z "$(git -C "$SITE3" status --porcelain)"
FAKE_ARCH=arm64 run_release "$ROOT3" "$SITE3" --notes "$NOTES"
check "arm64 is the windows-aarch64 platform" bash -c 'grep -q "\"windows-aarch64\"" "$0"' "$SITE3/$RELEASE_DESKTOP_SITE_DIR/latest.json"
ROOT4="$(new_root 4)"
SITE4="$(new_site 4)"
FAKE_ARCH=ia32 run_release "$ROOT4" "$SITE4" --notes "$NOTES"
check "an unknown architecture is refused" test "$STATUS" -ne 0
check "... and nothing reaches the website" test -z "$(git -C "$SITE4" status --porcelain)"

echo "--- prepare, review, then publish exactly what was prepared"
# A website with a bare "origin" next to it, which the publish preflight accepts (the real origin is the
# website's GitHub repository; nothing here ever pushes anywhere but into a temporary bare repository).
# Sets SITE_OUT and BARE_OUT. With "old" as the second argument the website already holds a published
# release, 0.12.0 (its setup in public/apps/ai-bridge/0.12.0/, and latest.json), committed and pushed.
# With SITE_PATH_LENGTH set, the website sits in a folder with a long name, so that its whole path is that many
# characters long (as git spells it: on Windows C:\..., the spelling MAX_PATH counts); with SITE_LONGPATHS=1 the
# website also has core.longpaths on, which Windows needs for a checkout whose files go over 260 characters.
new_site_with_origin() {
  local name="$1" fill
  BARE_OUT="$TMP/origin-$name.git"
  SITE_OUT="$TMP/site-$name"
  if [[ -n "${SITE_PATH_LENGTH:-}" ]]; then
    fill=$((SITE_PATH_LENGTH - $(native_path_length "$TMP/x/site-$name") + 1))
    [[ "$fill" -ge 1 ]] || fill=1
    SITE_OUT="$TMP/$(printf '%*s' "$fill" '' | tr ' ' d)/site-$name"
  fi
  git init -q --bare -b main "$BARE_OUT"
  mkdir -p "$SITE_OUT"
  git -C "$SITE_OUT" init -q -b main
  git -C "$SITE_OUT" config core.autocrlf false
  if [[ "${SITE_LONGPATHS:-}" == 1 ]]; then git -C "$SITE_OUT" config core.longpaths true; fi
  git -C "$SITE_OUT" config user.name test
  git -C "$SITE_OUT" config user.email test@example.invalid
  git -C "$SITE_OUT" config commit.gpgsign false
  echo "site" > "$SITE_OUT/README.md"
  if [[ "${2:-}" == old ]]; then
    mkdir -p "$SITE_OUT/$OLD_DIR"
    echo "old installer 0.12.0" > "$SITE_OUT/$OLD_DIR/$OLD_SETUP"
    echo '{"version":"0.12.0"}' > "$SITE_OUT/$RELEASE_DESKTOP_SITE_DIR/latest.json"
  fi
  git -C "$SITE_OUT" add -A
  git -C "$SITE_OUT" commit -q -m init
  git -C "$SITE_OUT" remote add origin "$BARE_OUT"
  git -C "$SITE_OUT" push -q origin main >/dev/null 2>&1
  # As git reports it: on Windows it spells the path another way than mktemp does.
  RELEASE_DESKTOP_ORIGINS+=("$(git -C "$SITE_OUT" remote get-url origin)")
}

OLD_DIR="$RELEASE_DESKTOP_SITE_DIR/0.12.0"
OLD_SETUP="ai-bridge-desktop-0.12.0-windows-x64-setup.exe"
OLD_FILE="$OLD_DIR/$OLD_SETUP"

# prepared <name> [old]: a root and a website with a bare origin (that holds release 0.12.0 when the second
# argument is "old"), and a release prepared in the website. Sets P_ROOT, P_SITE and P_BARE.
# If a function named PREPARED_BEFORE is set it is called with P_SITE first, to do something to the
# website that the prepare run must not notice (the website has to be clean for it).
prepared() {
  P_ROOT="$(new_root "$1")"
  new_site_with_origin "$1" "${2:-}"
  P_SITE="$SITE_OUT"
  P_BARE="$BARE_OUT"
  if [[ -n "${PREPARED_BEFORE:-}" ]]; then "$PREPARED_BEFORE" "$P_SITE"; fi
  run_release "$P_ROOT" "$P_SITE" --notes "$NOTES"
  [[ "$STATUS" -eq 0 ]] || fail "set-up: the prepare run for '$1' failed: $OUT"
}

# install_hook <website> <hook name> <shell commands>: a git hook in the website. They run in the work tree.
install_hook() {
  mkdir -p "$1/.git/hooks"
  printf '#!/bin/sh\n%s\n' "$3" > "$1/.git/hooks/$2"
  chmod +x "$1/.git/hooks/$2"
}

RELEASE_PATH="$RELEASE_DESKTOP_SITE_DIR/$FAKE_VERSION"
SETUP_NAME="ai-bridge-desktop-$FAKE_VERSION-windows-x64-setup.exe"
ZIP_NAME="ai-bridge-desktop-$FAKE_VERSION-source.zip"

# A git that does something first, once, when it is about to run a given subcommand: how a test makes a
# race happen at an exact point of the publish run (which calls this function, as it calls any git).
# RACE_ON is the subcommand ("push", "update-ref"), RACE_DO the name of the function to run before it
# (it runs in this shell). Both are cleared when it fires, so it fires once.
RACE_ON=""
RACE_DO=""
git() {
  if [[ -n "$GIT_FAIL_ON" ]]; then
    local failing on_seen=0 also_seen=0
    for failing in "$@"; do
      [[ "$failing" == "$GIT_FAIL_ON" ]] && on_seen=1
      [[ -n "$GIT_FAIL_ALSO" && "$failing" == "$GIT_FAIL_ALSO" ]] && also_seen=1
    done
    if [[ "$on_seen" == 1 && ( -z "$GIT_FAIL_ALSO" || "$also_seen" == 1 ) ]]; then
      echo "$GIT_FAIL_MESSAGE" >&2
      return 128
    fi
  fi
  if [[ -n "$RACE_ON" ]]; then
    local arg action
    for arg in "$@"; do
      if [[ "$arg" == "$RACE_ON" ]]; then
        action="$RACE_DO"
        RACE_ON=""
        RACE_DO=""
        "$action"
        break
      fi
    done
  fi
  command git "$@"
}
# A git that fails: while GIT_FAIL_ON names a subcommand, `git ... <that subcommand> ...` prints GIT_FAIL_MESSAGE
# and exits 128, as git does when it cannot read what it was asked for. With GIT_FAIL_ALSO set, only a command
# line that also holds that argument fails (`diff` + `--name-status` is the read-back's, not the `diff --cached`).
GIT_FAIL_ON=""
GIT_FAIL_ALSO=""
GIT_FAIL_MESSAGE=""
# The id HEAD of the P_ website had when a race fired: the commit the publish run had verified.
RACE_VERIFIED_HEAD=""
# Another process amends the website's HEAD: the installer in it becomes other bytes.
race_amend_head() {
  RACE_VERIFIED_HEAD="$(command git -C "$P_SITE" rev-parse HEAD)"
  echo "raced-evil" > "$P_SITE/$RELEASE_PATH/$SETUP_NAME"
  command git -C "$P_SITE" add "$RELEASE_PATH/$SETUP_NAME"
  command git -C "$P_SITE" commit -q --amend --no-edit
}
# Someone commits in the website (an empty commit of their own) after the publish run's commit.
race_user_commit() {
  RACE_VERIFIED_HEAD="$(command git -C "$P_SITE" rev-parse HEAD)"
  rm -f "$P_SITE/.git/hooks/pre-commit"
  command git -C "$P_SITE" commit -q --allow-empty -m "USER COMMIT"
}

# expect_refused <description> <fragment of the reason> [publish args...]: a --publish run on the P_ site
# (the defect is already applied) is refused with that reason, builds nothing, and changes neither the
# website's history nor its origin.
expect_refused() {
  local description="$1" fragment="$2" origin_before head_before
  shift 2
  origin_before="$(git -C "$P_BARE" rev-parse main)"
  head_before="$(git -C "$P_SITE" rev-parse HEAD)"
  local args=("$@")
  [[ ${#args[@]} -gt 0 ]] || args=(--publish)
  run_release "$P_ROOT" "$P_SITE" "${args[@]}"
  check "$description: refused" test "$STATUS" -ne 0
  check "$description: says why ($fragment)" contains "$OUT" "$fragment"
  check "$description: nothing built" test "$BUILD_CALLS-$ZIP_CALLS" = "0-0"
  check "$description: nothing pushed" test "$(git -C "$P_BARE" rev-parse main)" = "$origin_before"
  check "$description: nothing committed" test "$(git -C "$P_SITE" rev-parse HEAD)" = "$head_before"
}

# The happy path. The publish run has no signing key and no updater configuration to its name: it builds nothing.
prepared happy
HAPPY_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
check "the prepare run left the release uncommitted in the website" test "$(git -C "$P_SITE" status --porcelain)" = "?? public/"
SAVED_KEY="$TAURI_SIGNING_PRIVATE_KEY"
unset TAURI_SIGNING_PRIVATE_KEY
run_release "$P_ROOT" "$P_SITE" --publish
export TAURI_SIGNING_PRIVATE_KEY="$SAVED_KEY"
check "--publish publishes what the prepare run left" test "$STATUS" -eq 0
check "... without building or zipping" test "$BUILD_CALLS-$ZIP_CALLS" = "0-0"
check "... and says what it publishes" contains "$OUT" "$FAKE_VERSION/$SETUP_NAME"
check "origin's main moved to the website's commit" test "$(git -C "$P_BARE" rev-parse main)" = "$(git -C "$P_SITE" rev-parse HEAD)"
check "... which is a new commit" test "$(git -C "$P_BARE" rev-parse main)" != "$HAPPY_ORIGIN_BEFORE"
check "... named for the version" test "$(git -C "$P_SITE" log -1 --format=%s)" = "AI Bridge desktop $FAKE_VERSION"
check "... holding the release folder and the feed, and nothing else" \
  test "$(git -C "$P_SITE" show --name-only --format= HEAD | LC_ALL=C sort | paste -sd' ' -)" = "$RELEASE_PATH/$ZIP_NAME $RELEASE_PATH/$SETUP_NAME $RELEASE_PATH/$SETUP_NAME.sig $RELEASE_DESKTOP_SITE_DIR/latest.json"
check "the website is clean again" test -z "$(git -C "$P_SITE" status --porcelain)"
check "what origin holds is the installer this repository built, byte for byte" \
  bash -c 'git -C "$0" show "main:$1" | cmp -s - "$2"' "$P_BARE" "$RELEASE_PATH/$SETUP_NAME" "$P_ROOT/dist/$SETUP_NAME"
check "... and the feed origin holds is the one that was prepared" \
  bash -c 'git -C "$0" show "main:$1" | grep -q "\"version\": \"0.13.0\""' "$P_BARE" "$RELEASE_DESKTOP_SITE_DIR/latest.json"
check "... and it says that it read origin's main back and found that commit" contains "$OUT" "and origin's main is that commit"
check "the key and its password are never printed" not_contains "$OUT" "SECRET-"

# A second release: latest.json is then a changed file, not a new one.
FAKE_VERSION="0.14.0"
run_release "$P_ROOT" "$P_SITE" --notes "$NOTES"
check "a second release prepares on the published website" test "$STATUS" -eq 0
check "... leaving latest.json changed and the new folder untracked" \
  test "$(git -C "$P_SITE" status --porcelain | LC_ALL=C sort | paste -sd'|' -)" = " M $RELEASE_DESKTOP_SITE_DIR/latest.json|?? $RELEASE_DESKTOP_SITE_DIR/0.14.0/"
run_release "$P_ROOT" "$P_SITE" --publish
check "... and publishes (the feed may be a changed file)" test "$STATUS" -eq 0
check "... with the new version in the pushed feed" \
  bash -c 'git -C "$0" show "main:$1" | grep -q "\"version\": \"0.14.0\""' "$P_BARE" "$RELEASE_DESKTOP_SITE_DIR/latest.json"
check "... keeping the first release's folder in origin" \
  bash -c 'git -C "$0" cat-file -e "main:$1"' "$P_BARE" "$RELEASE_PATH/$SETUP_NAME"
FAKE_VERSION="0.13.0"

echo "--- --publish refuses, and changes nothing"
P_ROOT="$(new_root nothing)"
new_site_with_origin nothing
P_SITE="$SITE_OUT"
P_BARE="$BARE_OUT"
expect_refused "a website with no prepared release" "Nothing is prepared"

prepared notes
expect_refused "--notes together with --publish" "--notes is for the prepare run" --publish --notes "$NOTES"

prepared stray-tracked
echo "edit" >> "$P_SITE/README.md"
expect_refused "a changed file elsewhere in the website" "not the prepared release"
check "... naming it" contains "$OUT" "README.md"

prepared stray-untracked
echo "x" > "$P_SITE/public/other-page.html"
expect_refused "a new file elsewhere in the website" "not the prepared release"
check "... naming it" contains "$OUT" "public/other-page.html"

prepared stray-in-folder
echo "x" > "$P_SITE/$RELEASE_PATH/extra.txt"
expect_refused "a stray file in the release folder" "must hold exactly"

prepared no-sig
rm "$P_SITE/$RELEASE_PATH/$SETUP_NAME.sig"
expect_refused "a release folder without its .sig" "must hold exactly"

prepared no-zip
rm "$P_SITE/$RELEASE_PATH/$ZIP_NAME"
expect_refused "a release folder without the source zip" "must hold exactly"

prepared no-setup
rm "$P_SITE/$RELEASE_PATH/$SETUP_NAME" "$P_SITE/$RELEASE_PATH/$SETUP_NAME.sig"
expect_refused "a release folder without the installer" "no ai-bridge-desktop-$FAKE_VERSION-windows"

prepared other-version
mkdir -p "$P_SITE/$RELEASE_DESKTOP_SITE_DIR/0.12.0"
echo "old" > "$P_SITE/$RELEASE_DESKTOP_SITE_DIR/0.12.0/ai-bridge-desktop-0.12.0-source.zip"
expect_refused "a second release folder next to the prepared one" "unpublished release of 0.12.0"

prepared wrong-version
FAKE_VERSION="0.14.0"
expect_refused "a release for another version than desktop/Cargo.toml's" "desktop/Cargo.toml says 0.14.0"
FAKE_VERSION="0.13.0"

prepared feed-version
sed 's/"version": "0.13.0"/"version": "0.12.9"/' "$P_SITE/$RELEASE_DESKTOP_SITE_DIR/latest.json" > "$TMP/feed-edited.json"
cp "$TMP/feed-edited.json" "$P_SITE/$RELEASE_DESKTOP_SITE_DIR/latest.json"
expect_refused "a latest.json for another version" "says version 0.12.9"

prepared no-feed
rm "$P_SITE/$RELEASE_DESKTOP_SITE_DIR/latest.json"
expect_refused "a release without its latest.json" "latest.json is not new or changed"

prepared bad-feed
echo "not json" > "$P_SITE/$RELEASE_DESKTOP_SITE_DIR/latest.json"
expect_refused "a latest.json that is not the feed" "cannot be read as the update feed"

prepared tampered-dist
echo "tampered" >> "$P_ROOT/dist/$SETUP_NAME"
expect_refused "an installer that differs from this repository's dist/" "is not the file this repository built"

prepared tampered-site
echo "tampered" >> "$P_SITE/$RELEASE_PATH/$ZIP_NAME"
expect_refused "a source zip that was edited in the website" "is not the file this repository built"

prepared no-dist
rm "$P_ROOT/dist/$ZIP_NAME"
expect_refused "a dist/ that no longer holds the build" "does not exist in this repository"

prepared wrong-origin
git -C "$P_SITE" remote set-url origin "$TMP/some-other-repository.git"
expect_refused "a website whose origin is not the website repository" "origin must be"

prepared wrong-branch
git -C "$P_SITE" checkout -q -b topic
expect_refused "a website that is not on main" "main branch"

prepared behind
BEHIND_CLONE="$TMP/behind-clone"
git clone -q "$P_BARE" "$BEHIND_CLONE" >/dev/null 2>&1
git -C "$BEHIND_CLONE" config core.autocrlf false
echo "newer" > "$BEHIND_CLONE/NEWER.md"
git -C "$BEHIND_CLONE" add -A
git_quiet -C "$BEHIND_CLONE" commit -m "newer site change"
git -C "$BEHIND_CLONE" push -q origin HEAD:main >/dev/null 2>&1
expect_refused "a website that is behind origin/main" "must match origin/main"

echo "--- --publish refuses a push that would go anywhere but to the origin it checked (I1)"
# new_elsewhere <name>: a bare repository that is not the website's origin; its path as git spells it.
new_elsewhere() {
  git init -q --bare -b main "$TMP/elsewhere-$1.git"
  git -C "$TMP/elsewhere-$1.git" rev-parse --absolute-git-dir
}
# The preflight reads where a push goes with `git remote get-url --push --all`; that must apply
# url.<base>.pushInsteadOf and remote.<name>.pushurl, or the check below is blind to them.
PIO_PROBE="$TMP/pio-probe"
git init -q "$PIO_PROBE"
git -C "$PIO_PROBE" remote add origin https://example.invalid/site.git
git -C "$PIO_PROBE" config "url.https://elsewhere.invalid/.pushInsteadOf" "https://example.invalid/"
check "git remote get-url --push applies url.<base>.pushInsteadOf" test "$(git -C "$PIO_PROBE" remote get-url --push origin)" = "https://elsewhere.invalid/site.git"
check "... and git remote get-url (the fetch url) does not" test "$(git -C "$PIO_PROBE" remote get-url origin)" = "https://example.invalid/site.git"
git -C "$PIO_PROBE" config remote.origin.pushurl "https://pushurl.invalid/site.git"
check "git remote get-url --push gives a remote.origin.pushurl" test "$(git -C "$PIO_PROBE" remote get-url --push origin)" = "https://pushurl.invalid/site.git"
git -C "$PIO_PROBE" config --add remote.origin.pushurl "https://pushurl2.invalid/site.git"
check "... and all of several" test "$(git -C "$PIO_PROBE" remote get-url --push --all origin | wc -l | tr -d ' ')" -eq 2

prepared push-pushurl
ELSEWHERE="$(new_elsewhere pushurl)"
git -C "$P_SITE" config remote.origin.pushurl "$ELSEWHERE"
expect_refused "a website whose origin has a remote.origin.pushurl elsewhere" "not to the origin that was checked"
check "... naming where the push would go" contains "$OUT" "elsewhere-pushurl.git"
check "... and the other repository got nothing" test -z "$(git -C "$ELSEWHERE" for-each-ref)"

prepared push-insteadof
ELSEWHERE="$(new_elsewhere insteadof)"
git -C "$P_SITE" config "url.$ELSEWHERE.pushInsteadOf" "$(git -C "$P_SITE" remote get-url origin)"
check "set-up: the push url is the rewritten one, the fetch url is not" \
  test "$(git -C "$P_SITE" remote get-url --push origin)" = "$ELSEWHERE" -a "$(git -C "$P_SITE" remote get-url origin)" != "$ELSEWHERE"
expect_refused "a website whose origin has a url.<base>.pushInsteadOf rule that rewrites the push" "not to the origin that was checked"
check "... naming where the push would go" contains "$OUT" "elsewhere-insteadof.git"
check "... and the other repository got nothing" test -z "$(git -C "$ELSEWHERE" for-each-ref)"

prepared push-two-pushurls
ELSEWHERE="$(new_elsewhere two)"
git -C "$P_SITE" config --add remote.origin.pushurl "$(git -C "$P_SITE" remote get-url origin)"
git -C "$P_SITE" config --add remote.origin.pushurl "$ELSEWHERE"
expect_refused "a website whose origin has two pushurls, one of them the origin" "goes to 2 URLs"
check "... and the other repository got nothing" test -z "$(git -C "$ELSEWHERE" for-each-ref)"

prepared push-two-urls
ELSEWHERE="$(new_elsewhere twourls)"
git -C "$P_SITE" config --add remote.origin.url "$ELSEWHERE"
expect_refused "a website whose origin has a second url (a push goes to every url)" "goes to 2 URLs"
check "... and the other repository got nothing" test -z "$(git -C "$ELSEWHERE" for-each-ref)"

prepared push-same-pushurl
git -C "$P_SITE" config remote.origin.pushurl "$(git -C "$P_SITE" remote get-url origin)"
run_release "$P_ROOT" "$P_SITE" --publish
check "a pushurl that is the origin itself is no redirection: the publish goes through" test "$STATUS" -eq 0
check "... and origin got the commit" test "$(git -C "$P_BARE" rev-parse main)" = "$(git -C "$P_SITE" rev-parse HEAD)"

echo "--- --publish refuses a latest.json that is not the one the prepare run wrote (S2)"
FEED_REL="$RELEASE_DESKTOP_SITE_DIR/latest.json"
RECORD_NAME="release-$FAKE_VERSION.feed.json"
# edit_feed <file> <python statements on the parsed feed d>
edit_feed() {
  "${PYTHON[@]}" - "$1" "$2" <<'PY'
import json
import sys

path, code = sys.argv[1:3]
d = json.load(open(path, encoding='utf-8'))
exec(code)
json.dump(d, open(path, 'w', encoding='utf-8', newline='\n'), ensure_ascii=False)
PY
}

prepared s2-edited-feed
edit_feed "$P_SITE/$FEED_REL" "
for entry in d['platforms'].values():
    entry['url'] = 'https://evil.example/payload.exe'
    entry['signature'] = 'AAAA'
d['platforms']['darwin-aarch64'] = {'url': 'https://evil.example/mac.tar.gz', 'signature': 'BBBB'}
d['notes'] = 'edited after prepare'
"
expect_refused "a latest.json edited after the prepare run (url, signature, an added platform, notes)" "is not the feed a prepare run writes"
check "... naming what is wrong with it" contains "$OUT" "darwin-aarch64"
check "... and origin's feed was not replaced" test "$(git -C "$P_BARE" cat-file -e "main:$FEED_REL" 2>/dev/null; echo $?)" -ne 0

prepared feed-notes
edit_feed "$P_SITE/$FEED_REL" "d['notes'] = 'edited after prepare'"
expect_refused "a latest.json with only its notes edited" "differs from dist/$RECORD_NAME"

prepared feed-platform
edit_feed "$P_SITE/$FEED_REL" "d['platforms']['darwin-aarch64'] = {'url': 'https://birkankader.com/x', 'signature': 'BB'}"
expect_refused "a latest.json with another platform added" "its platforms are [windows-x86_64, darwin-aarch64]"

prepared feed-url
edit_feed "$P_SITE/$FEED_REL" "d['platforms']['windows-x86_64']['url'] = 'https://evil.example/payload.exe'"
expect_refused "a latest.json whose url was changed" "url is \"https://evil.example/payload.exe\""

prepared feed-signature
edit_feed "$P_SITE/$FEED_REL" "d['platforms']['windows-x86_64']['signature'] = 'AAAA'"
expect_refused "a latest.json whose signature was changed" "signature is not the content of the installer .sig file"

prepared feed-entry-key
edit_feed "$P_SITE/$FEED_REL" "d['platforms']['windows-x86_64']['extra'] = 1"
expect_refused "a latest.json whose platform entry has another key" "must hold only a signature and a url"

prepared record-missing
rm "$P_ROOT/dist/$RECORD_NAME"
expect_refused "no record of the prepared feed in dist/" "$RECORD_NAME does not exist"

prepared record-edited
edit_feed "$P_ROOT/dist/$RECORD_NAME" "d['notes'] = 'another text'"
expect_refused "a record that is not the staged latest.json" "differs from dist/$RECORD_NAME"

prepared record-and-feed-edited
EVIL_URL="d['platforms']['windows-x86_64']['url'] = 'https://evil.example/payload.exe'"
edit_feed "$P_SITE/$FEED_REL" "$EVIL_URL"
cp "$P_SITE/$FEED_REL" "$P_ROOT/dist/$RECORD_NAME"
expect_refused "latest.json and the record edited alike (the record proves nothing the installer's name and .sig do not)" "is not the feed a prepare run writes"

prepared record-platform-edited
edit_feed "$P_ROOT/dist/$RECORD_NAME" "$EVIL_URL"
expect_refused "a record whose platform entry is not what the prepare run derives" "the record of the feed the prepare run wrote"

echo "--- --publish pins the shape of latest.json, also when the record was edited the same way (I2)"
# edit_both <python statements>: the same edit to the staged latest.json and to the record, so that
# nothing but the shape of the feed can tell.
edit_both() {
  edit_feed "$P_SITE/$FEED_REL" "$1"
  cp "$P_SITE/$FEED_REL" "$P_ROOT/dist/$RECORD_NAME"
}

prepared shape-extra-key
edit_both "d['extra'] = 'x'"
expect_refused "a latest.json and record with a top-level key the prepare run does not write" "its top-level keys are [version, notes, pub_date, platforms, extra]"

prepared shape-missing-key
edit_both "del d['notes']"
expect_refused "a latest.json and record without \"notes\"" "its top-level keys are [version, pub_date, platforms]"

prepared shape-notes-object
edit_both "d['notes'] = {'en': 'Faster start.'}"
expect_refused "a latest.json and record whose \"notes\" is an object" "its \"notes\" is not a string"

prepared shape-notes-null
edit_both "d['notes'] = None"
expect_refused "... or null" "its \"notes\" is not a string"

prepared shape-pub-date
edit_both "d['pub_date'] = 'yesterday'"
expect_refused "a latest.json and record whose \"pub_date\" is not a date" "its \"pub_date\" is \"yesterday\""

prepared shape-table
# shape_problem <python statements>: what the feed check says about the prepared feed after the edit,
# nothing when it finds none.
SHAPE_URL="$RELEASE_DESKTOP_BASE_URL/$FAKE_VERSION/$SETUP_NAME"
shape_problem() {
  cp "$P_SITE/$FEED_REL" "$TMP/shape.json"
  edit_feed "$TMP/shape.json" "$1"
  if release_desktop_feed_has_problem "$TMP/shape.json" "$FAKE_VERSION" windows-x86_64 "$SHAPE_URL" "$P_ROOT/dist/$SETUP_NAME.sig"; then
    echo "$FEED_PROBLEM"
  fi
}
check "the feed the prepare run wrote passes the check" test -z "$(shape_problem 'pass')"
for STAMP in 2026-10-28T10:15:30Z 2026-10-28T10:15:30.250Z 2026-10-28T10:15:30+03:00 2026-10-28T10:15:30.5-07:00 2028-02-29T23:59:59Z 2026-12-31T23:59:59Z; do
  check "a pub_date of $STAMP (RFC 3339) is accepted" test -z "$(shape_problem "d['pub_date'] = '$STAMP'")"
done
for STAMP in yesterday 2026-10-28 "2026-10-28 10:15:30Z" 2026-10-28T10:15:30 2026-13-01T10:15:30Z 2026-00-10T10:15:30Z 2026-02-30T10:15:30Z 2027-02-29T10:15:30Z 2026-10-28T24:00:00Z 2026-10-28T10:60:00Z 2026-10-28T10:15:60Z 2026-10-28T10:15:30+24:00 2026-10-28T10:15:30+0300 ""; do
  check "a pub_date of '$STAMP' is refused" contains "$(shape_problem "d['pub_date'] = '$STAMP'")" "not an RFC 3339 date-time"
done
check "a pub_date that is a number is refused" contains "$(shape_problem "d['pub_date'] = 1700000000")" "not an RFC 3339 date-time"
check "a pub_date of null is refused" contains "$(shape_problem "d['pub_date'] = None")" "not an RFC 3339 date-time"
check "notes as a list are refused" contains "$(shape_problem "d['notes'] = ['a']")" "\"notes\" is not a string"
check "notes as an empty string are a string, so they pass the shape check" test -z "$(shape_problem "d['notes'] = ''")"
check "a renamed top-level key is refused" contains "$(shape_problem "d['pubDate'] = d.pop('pub_date')")" "top-level keys"
check "a version of another release is still told apart from a bad shape" contains "$(shape_problem "d['version'] = '0.12.9'")" "0.12.9"

echo "--- --publish refuses a .sig that does not carry the version"
prepared sig-no-version
fake_sig "$(printf 'timestamp:1700000000\tfile:setup.exe')" > "$P_ROOT/dist/$SETUP_NAME.sig"
cp "$P_ROOT/dist/$SETUP_NAME.sig" "$P_SITE/$RELEASE_PATH/$SETUP_NAME.sig"
expect_refused "a .sig, in dist/ and in the website alike, that signs no version" "does not sign version $FAKE_VERSION"

prepared sig-other-version
fake_sig "$(good_comment 0.12.0)" > "$P_ROOT/dist/$SETUP_NAME.sig"
cp "$P_ROOT/dist/$SETUP_NAME.sig" "$P_SITE/$RELEASE_PATH/$SETUP_NAME.sig"
expect_refused "a .sig of another version" "carries version:0.12.0"

prepared sig-two-versions
fake_sig "$(printf 'timestamp:1700000000\tversion:0.12.0\tversion:0.13.0')" > "$P_ROOT/dist/$SETUP_NAME.sig"
cp "$P_ROOT/dist/$SETUP_NAME.sig" "$P_SITE/$RELEASE_PATH/$SETUP_NAME.sig"
expect_refused "a .sig whose signed comment carries two version fields (I3)" "must carry exactly one, version:$FAKE_VERSION"

echo "--- --publish refuses files that git hides from status (S3, S4, S5)"
hide_assume_unchanged() { git -C "$1" update-index --assume-unchanged "$OLD_FILE"; echo "TAMPERED old installer" > "$1/$OLD_FILE"; }
hide_skip_worktree() { git -C "$1" update-index --skip-worktree "$OLD_FILE"; echo "TAMPERED old installer" > "$1/$OLD_FILE"; }
hide_skip_worktree_deleted() { git -C "$1" update-index --skip-worktree "$OLD_FILE"; rm -f "$1/$OLD_FILE"; }

PREPARED_BEFORE=hide_assume_unchanged prepared s4-assume-unchanged old
expect_refused "an older release changed on disk and marked assume-unchanged" "hides files"
check "... naming the file" contains "$OUT" "$OLD_FILE"
check "... and origin's old installer is untouched" test "$(git -C "$P_BARE" show "main:$OLD_FILE")" = "old installer 0.12.0"

PREPARED_BEFORE=hide_skip_worktree prepared s3-skip-worktree old
expect_refused "an older release changed on disk and marked skip-worktree" "hides files"
check "... naming the file" contains "$OUT" "$OLD_FILE"
check "... and origin's old installer is untouched" test "$(git -C "$P_BARE" show "main:$OLD_FILE")" = "old installer 0.12.0"

PREPARED_BEFORE=hide_skip_worktree_deleted prepared s5-skip-worktree-deleted old
expect_refused "an older release deleted from disk and marked skip-worktree" "hides files"
check "... and origin still has the old installer" git -C "$P_BARE" cat-file -e "main:$OLD_FILE"

prepared flag-elsewhere old
git -C "$P_SITE" update-index --assume-unchanged README.md
run_release "$P_ROOT" "$P_SITE" --publish
check "a flag on a file outside public/apps/ai-bridge is none of its business" test "$STATUS" -eq 0

echo "--- --publish says what actually happened to an older release's files"
prepared old-deleted old
rm "$P_SITE/$OLD_FILE"
expect_refused "an older release's file deleted in the website" "already committed"
check "... naming the file" contains "$OUT" "$OLD_FILE"
check "... and not calling the release unpublished" not_contains "$OUT" "unpublished release"

prepared old-edited old
echo "edit" >> "$P_SITE/$OLD_FILE"
expect_refused "an older release's file edited in the website" "already committed"
check "... and not calling the release unpublished" not_contains "$OUT" "unpublished release"

prepared old-added old
echo "x" > "$P_SITE/$OLD_DIR/extra.txt"
expect_refused "a file added to an older release's folder" "already committed"
check "... and not calling the release unpublished" not_contains "$OUT" "unpublished release"

echo "--- --publish reads its commit back before it pushes (S7)"
prepared hook-swap
install_hook "$P_SITE" pre-commit "echo swapped > $RELEASE_PATH/$SETUP_NAME
git add $RELEASE_PATH/$SETUP_NAME"
expect_refused "a pre-commit hook of the website that swaps the installer" "as committed, is not dist/$SETUP_NAME"
check "... saying nothing was pushed and the commit was undone" contains "$OUT" "That commit was undone"
check "... leaving the release staged in the website" test "$(git -C "$P_SITE" diff --cached --name-only | wc -l | tr -d ' ')" -eq 4
run_release "$P_ROOT" "$P_SITE" --publish
check "... where a further run is refused as well: the installer is no longer the built one" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "is not the file this repository built"

prepared hook-extra-file
install_hook "$P_SITE" pre-commit "echo x > $RELEASE_DESKTOP_SITE_DIR/extra.txt
git add $RELEASE_DESKTOP_SITE_DIR/extra.txt"
expect_refused "a pre-commit hook that adds a file to the commit" "the commit must add the three files"
check "... naming the file" contains "$OUT" "$RELEASE_DESKTOP_SITE_DIR/extra.txt"

prepared hook-feed
install_hook "$P_SITE" pre-commit "echo '{}' > $FEED_REL
git add $FEED_REL"
expect_refused "a pre-commit hook that rewrites latest.json" "as committed, is not dist/$RECORD_NAME"

prepared hook-second-commit
install_hook "$P_SITE" post-commit 'unset GIT_INDEX_FILE
if [ ! -e .git/second-commit ]; then : > .git/second-commit; git commit --allow-empty -q -m extra; fi'
SECOND_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
run_release "$P_ROOT" "$P_SITE" --publish
check "a hook that makes a second commit is refused" test "$STATUS" -ne 0
check "... saying HEAD is not the one commit this run made" contains "$OUT" "not the one commit this run made"
check "... nothing is pushed" test "$(git -C "$P_BARE" rev-parse main)" = "$SECOND_ORIGIN_BEFORE"
check "... and nothing is undone: commits that are not this run's are left alone" test "$(git -C "$P_SITE" log --oneline | wc -l | tr -d ' ')" -eq 3

prepared hook-runs
install_hook "$P_SITE" pre-commit ': > .git/pre-commit-ran'
run_release "$P_ROOT" "$P_SITE" --publish
check "a hook that changes nothing does not stop the publish" test "$STATUS" -eq 0
check "... and the website's hooks do run" test -e "$P_SITE/.git/pre-commit-ran"

echo "--- --publish reads the commit back with git cat-file: a long website path is no obstacle, and a git that fails is not a mismatch (LOW-1)"
# `git show <id>:<path>` stats its argument as a file name, and on Windows git refuses that name ("Filename too
# long") once the checkout's own path is more than about 140 characters; a read-back made with it reported every
# file as differing. 165 characters is in that range and still short enough for git to add the files; 190 is past
# the 180 where git needs core.longpaths.
SITE_PATH_LENGTH=165 prepared long-path
check "the website checkout is at a path of 165 characters or more" test "$(native_path_length "$P_SITE")" -ge 165
run_release "$P_ROOT" "$P_SITE" --publish
check "a website at a path of 165 characters publishes" test "$STATUS" -eq 0
check "... without a read-back complaint" not_contains "$OUT" "as committed"
check "... and origin got the commit" test "$(git -C "$P_BARE" rev-parse main)" = "$(git -C "$P_SITE" rev-parse HEAD)"
check "... with the installer this repository built, byte for byte" \
  bash -c 'git -C "$0" cat-file blob "main:$1" | cmp -s - "$2"' "$P_BARE" "$RELEASE_PATH/$SETUP_NAME" "$P_ROOT/dist/$SETUP_NAME"

SITE_PATH_LENGTH=190 SITE_LONGPATHS=1 prepared longer-path
check "the website checkout is at a path of 190 characters or more" test "$(native_path_length "$P_SITE")" -ge 190
run_release "$P_ROOT" "$P_SITE" --publish
check "a website at a path of more than 180 characters publishes" test "$STATUS" -eq 0
check "... and origin got the commit" test "$(git -C "$P_BARE" rev-parse main)" = "$(git -C "$P_SITE" rev-parse HEAD)"

prepared git-fails
GIT_FAIL_PARENT="$(git -C "$P_SITE" rev-parse HEAD)"
GIT_FAIL_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
GIT_FAIL_ON=cat-file
GIT_FAIL_MESSAGE="fatal: simulated failure of git cat-file (test)"
run_release "$P_ROOT" "$P_SITE" --publish
GIT_FAIL_ON=""
check "a git that cannot read the committed files back: the publish is refused" test "$STATUS" -ne 0
check "... saying git could not read them" contains "$OUT" "git could not read"
check "... naming a file" contains "$OUT" "$RELEASE_PATH/$SETUP_NAME"
check "... with git's own words" contains "$OUT" "simulated failure of git cat-file (test)"
check "... not calling a file different" not_contains "$OUT" "as committed, is not"
check "... not blaming a hook of the website" not_contains "$OUT" "A git hook of the website"
check "... saying nothing was pushed" contains "$OUT" "Nothing was pushed"
check "... undoing the commit, as for a mismatch" contains "$OUT" "That commit was undone"
check "... so HEAD is back on the commit it was" test "$(git -C "$P_SITE" rev-parse HEAD)" = "$GIT_FAIL_PARENT"
check "... with the release staged in the website again" test "$(git -C "$P_SITE" diff --cached --name-only | wc -l | tr -d ' ')" -eq 4
check "... and origin untouched" test "$(git -C "$P_BARE" rev-parse main)" = "$GIT_FAIL_ORIGIN_BEFORE"
run_release "$P_ROOT" "$P_SITE" --publish
check "with git working again the same release publishes" test "$STATUS" -eq 0

echo "--- --publish: a git that fails in the read-back anywhere but cat-file is no hook's doing, and no mismatch (INFO-A)"
# git diff --name-status fails: HEAD is proved to be exactly one commit on the parent by then, so the commit is
# undone as for a cat-file that fails, and git's words are what is reported. Before, the run just stopped, with the
# commit left on the website's main and "Nothing was pushed" said nowhere.
prepared diff-fails
DIFF_PARENT="$(git -C "$P_SITE" rev-parse HEAD)"
DIFF_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
GIT_FAIL_ON="diff"
GIT_FAIL_ALSO=--name-status
GIT_FAIL_MESSAGE="fatal: simulated failure of git diff (test)"
run_release "$P_ROOT" "$P_SITE" --publish
GIT_FAIL_ON=""
GIT_FAIL_ALSO=""
check "a git diff that fails in the read-back: the publish is refused" test "$STATUS" -ne 0
check "... saying git could not list what the commit changes" contains "$OUT" "git could not list what the commit this run made changes"
check "... with git's own words" contains "$OUT" "simulated failure of git diff (test)"
check "... saying nothing was pushed" contains "$OUT" "Nothing was pushed"
check "... undoing the commit, as for a cat-file that fails" contains "$OUT" "That commit was undone"
check "... calling it git failing, not a file that differs" contains "$OUT" "That is git failing, not a file that differs"
check "... not blaming a hook of the website" not_contains "$OUT" "A git hook of the website"
check "... and not reporting a listing that was never read as one that differs" not_contains "$OUT" "the commit must add the three files"
check "... so HEAD is back on the commit it was" test "$(git -C "$P_SITE" rev-parse HEAD)" = "$DIFF_PARENT"
check "... with the release staged in the website again" test "$(git -C "$P_SITE" diff --cached --name-only | wc -l | tr -d ' ')" -eq 4
check "... and origin untouched" test "$(git -C "$P_BARE" rev-parse main)" = "$DIFF_ORIGIN_BEFORE"
run_release "$P_ROOT" "$P_SITE" --publish
check "with git working again the same release publishes" test "$STATUS" -eq 0

# git rev-list fails: nothing is known about HEAD, so nothing is undone (as when a hook made more commits), and the
# message is git's, not "a git hook made more commits, or none was made".
prepared revlist-fails
REVLIST_PARENT="$(git -C "$P_SITE" rev-parse HEAD)"
REVLIST_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
GIT_FAIL_ON=rev-list
GIT_FAIL_MESSAGE="fatal: simulated failure of git rev-list (test)"
run_release "$P_ROOT" "$P_SITE" --publish
GIT_FAIL_ON=""
check "a git rev-list that fails in the read-back: the publish is refused" test "$STATUS" -ne 0
check "... saying git could not read the history" contains "$OUT" "git could not read the website's history"
check "... with git's own words" contains "$OUT" "simulated failure of git rev-list (test)"
check "... not blaming a hook for it" not_contains "$OUT" "a git hook made more commits"
check "... nor saying HEAD is not the one commit" not_contains "$OUT" "not the one commit this run made"
check "... saying nothing was pushed and nothing was undone" contains "$OUT" "Nothing was pushed, and nothing was undone"
check "... and nothing was undone: the run's commit is still HEAD, on the parent" test "$(git -C "$P_SITE" rev-parse HEAD~1)" = "$REVLIST_PARENT"
check "... with origin untouched" test "$(git -C "$P_BARE" rev-parse main)" = "$REVLIST_ORIGIN_BEFORE"

echo "--- --publish with a temp folder that is not there says so, and does not blame git (INFO-6)"
# TMPDIR names a folder that does not exist (or the disk is full): mktemp cannot make the folder a read-back reads
# git's answer into, and git is not even run. That used to be reported as "git could not read the website's history
# ... That is git failing", with a sentence of the script's own as "git said". The status of that read is
# RELEASE_DESKTOP_NO_SCRATCH now, which no run of git ends with, and the callers say "could not make a temp file:
# check TMPDIR". The three places a read-back reads are tried: the history (rev-list), what the commit changes and
# the files (diff, cat-file), and origin's main after the push (ls-remote). Nothing but the words differs from a git
# that fails: the same commit is undone, or kept, and nothing is pushed (apart from the case after the push).
TMPDIR_WAS_SET="${TMPDIR+set}"
TMPDIR_WAS="${TMPDIR-}"
break_tmpdir() { export TMPDIR="$TMP/no-such-temp-folder"; }
restore_tmpdir() {
  if [[ -n "$TMPDIR_WAS_SET" ]]; then export TMPDIR="$TMPDIR_WAS"; else unset TMPDIR; fi
}
check "(set-up: with TMPDIR broken, mktemp fails)" bash -c 'TMPDIR="$0" mktemp -d >/dev/null 2>&1; [ $? -ne 0 ]' "$TMP/no-such-temp-folder"
check "(set-up: the status is not one that git ends with)" test "$RELEASE_DESKTOP_NO_SCRATCH" -ne 0 -a "$RELEASE_DESKTOP_NO_SCRATCH" -ne 1 -a "$RELEASE_DESKTOP_NO_SCRATCH" -ne 2 -a "$RELEASE_DESKTOP_NO_SCRATCH" -ne 128 -a "$RELEASE_DESKTOP_NO_SCRATCH" -ne 129

# The whole publish run with the temp folder gone: the first read-back is the history.
prepared tmpdir-gone
TMPDIR_PARENT="$(git -C "$P_SITE" rev-parse HEAD)"
TMPDIR_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
break_tmpdir
run_release "$P_ROOT" "$P_SITE" --publish
restore_tmpdir
check "a TMPDIR that is not there: the publish is refused" test "$STATUS" -ne 0
check "... saying a temp file could not be made, and what to check" contains "$OUT" "could not make a temp file: check TMPDIR"
check "... not saying git could not read the history" not_contains "$OUT" "git could not read the website's history"
check "... not calling it git failing" not_contains "$OUT" "That is git failing"
check "... with no 'git said' for a sentence git never said" not_contains "$OUT" "git said:"
check "... saying nothing was pushed and nothing was undone" contains "$OUT" "Nothing was pushed, and nothing was undone"
check "... and nothing was undone: the run's commit is still HEAD, on the parent" test "$(git -C "$P_SITE" rev-parse HEAD~1)" = "$TMPDIR_PARENT"
check "... with origin untouched" test "$(git -C "$P_BARE" rev-parse main)" = "$TMPDIR_ORIGIN_BEFORE"

# The temp folder goes after the history was read: the listing of what the commit changes and the files cannot be
# read. The history proved HEAD to be the one commit, so it is undone, as for a git that fails there.
prepared tmpdir-gone-later
TMPDIR2_PARENT="$(git -C "$P_SITE" rev-parse HEAD)"
TMPDIR2_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
RACE_ON=rev-list
RACE_DO=break_tmpdir
run_release "$P_ROOT" "$P_SITE" --publish
restore_tmpdir
check "a temp folder that goes after the history was read: the publish is refused" test "$STATUS" -ne 0
check "... saying a temp file could not be made, and what to check" contains "$OUT" "could not make a temp file: check TMPDIR"
check "... saying git was not asked what the commit changes" contains "$OUT" "git was not asked what the commit this run made changes"
check "... nor to read the files back (4 of them)" contains "$OUT" "git was not asked to read 4 file(s) back"
check "... naming a file" contains "$OUT" "$RELEASE_PATH/$SETUP_NAME"
check "... not calling it git failing" not_contains "$OUT" "That is git failing"
check "... not saying git could not list or read" bash -c '[[ "$0" != *"git could not list"* && "$0" != *"git could not read"* ]]' "$OUT"
check "... saying it is the temp folder failing, not a file that differs" contains "$OUT" "That is the temp folder failing, not a file that differs"
check "... saying nothing was pushed" contains "$OUT" "Nothing was pushed"
check "... undoing the commit, as for a git that fails there" contains "$OUT" "That commit was undone"
check "... so HEAD is back on the commit it was" test "$(git -C "$P_SITE" rev-parse HEAD)" = "$TMPDIR2_PARENT"
check "... with the release staged in the website again" test "$(git -C "$P_SITE" diff --cached --name-only | wc -l | tr -d ' ')" -eq 4
check "... and origin untouched" test "$(git -C "$P_BARE" rev-parse main)" = "$TMPDIR2_ORIGIN_BEFORE"
run_release "$P_ROOT" "$P_SITE" --publish
check "with the temp folder back the same release publishes" test "$STATUS" -eq 0

# The temp folder goes between the push and the read-back of origin's main. The push cannot be undone, so the run
# says it went through, that it does not know what origin holds, and where to look.
prepared tmpdir-gone-after-push
RACE_ON=push
RACE_DO=break_tmpdir
run_release "$P_ROOT" "$P_SITE" --publish
restore_tmpdir
check "a temp folder that goes after the push: the publish fails" test "$STATUS" -ne 0
check "... saying the push went through" contains "$OUT" "The push of commit $(git -C "$P_SITE" rev-parse HEAD) went through"
check "... saying a temp file could not be made, and what to check" contains "$OUT" "could not make a temp file: check TMPDIR"
check "... not saying git could not read origin's main back" not_contains "$OUT" "git could not read origin's main back"
check "... saying the push cannot be undone" contains "$OUT" "cannot be undone"
check "... and not announcing a success" not_contains "$OUT" "Pushed the release files"
check "... the push did go through" test "$(git -C "$P_BARE" rev-parse main)" = "$(git -C "$P_SITE" rev-parse HEAD)"

echo "--- --publish after a push that failed: the commit stays in the website, and the deploy skill's two ways out work (INFO-7)"
# A push that origin refuses (here a pre-receive hook) leaves the release commit local, which the rerun reports as
# "Nothing is prepared": the work tree is clean. The skill tells the user what to do then, and the script does
# nothing about it: the commit is named in the run's output (git's own "[main <id>]" line), and the user either
# pushes it by hand, the way the script does, or undoes it with `git reset --soft HEAD~1` (the files stay staged,
# which is the state the prepare run left) and runs the publish again.
prepared push-fails
PUSHFAIL_PARENT="$(git -C "$P_SITE" rev-parse HEAD)"
PUSHFAIL_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
mkdir -p "$P_BARE/hooks"
printf '#!/bin/sh\necho "refused by the test" >&2\nexit 1\n' > "$P_BARE/hooks/pre-receive"
chmod +x "$P_BARE/hooks/pre-receive"
run_release "$P_ROOT" "$P_SITE" --publish
PUSHFAIL_COMMIT="$(git -C "$P_SITE" rev-parse HEAD)"
check "a push that origin refuses: the publish fails" test "$STATUS" -ne 0
check "... the run's output names the commit it made (git's own line)" contains "$OUT" "[main $(git -C "$P_SITE" rev-parse --short HEAD)]"
check "... the commit stays in the website, on the parent" test "$(git -C "$P_SITE" rev-parse HEAD~1)" = "$PUSHFAIL_PARENT"
check "... and origin has nothing new" test "$(git -C "$P_BARE" rev-parse main)" = "$PUSHFAIL_ORIGIN_BEFORE"
run_release "$P_ROOT" "$P_SITE" --publish
check "a rerun finds nothing prepared in the website and fails" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "Nothing is prepared"
rm -f "$P_BARE/hooks/pre-receive"
git -C "$P_SITE" reset -q --soft HEAD~1
check "'git reset --soft HEAD~1' puts the release back as the prepare run left it (staged)" test "$(git -C "$P_SITE" diff --cached --name-only | wc -l | tr -d ' ')" -eq 4
run_release "$P_ROOT" "$P_SITE" --publish
check "... and the publish run then succeeds" test "$STATUS" -eq 0
check "... with origin on the new commit" test "$(git -C "$P_BARE" rev-parse main)" = "$(git -C "$P_SITE" rev-parse HEAD)"

prepared push-fails-by-hand
mkdir -p "$P_BARE/hooks"
printf '#!/bin/sh\nexit 1\n' > "$P_BARE/hooks/pre-receive"
chmod +x "$P_BARE/hooks/pre-receive"
run_release "$P_ROOT" "$P_SITE" --publish
BYHAND_COMMIT="$(git -C "$P_SITE" rev-parse HEAD)"
check "(set-up: the push was refused and the commit is local)" test "$STATUS" -ne 0 -a "$(git -C "$P_BARE" rev-parse main)" != "$BYHAND_COMMIT"
rm -f "$P_BARE/hooks/pre-receive"
git -C "$P_SITE" push -q origin "$BYHAND_COMMIT^{commit}:refs/heads/main" > /dev/null 2>&1
check "pushing the commit by hand, the way the script does, puts it on origin" test "$(git -C "$P_BARE" rev-parse main)" = "$BYHAND_COMMIT"

echo "--- --publish pushes the commit it verified, and its undo never drops a commit that is not its own (L1, L2)"
prepared race-push
RACE_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
RACE_ON=push
RACE_DO=race_amend_head
run_release "$P_ROOT" "$P_SITE" --publish
check "another process amends HEAD between the read-back and the push: the publish still succeeds" test "$STATUS" -eq 0
check "... HEAD did move" test "$(git -C "$P_SITE" rev-parse HEAD)" != "$RACE_VERIFIED_HEAD"
check "... origin got the commit that was verified, not the moved HEAD" test "$(git -C "$P_BARE" rev-parse main)" = "$RACE_VERIFIED_HEAD"
check "... so origin's installer is the one this repository built, not the raced one" \
  bash -c 'git -C "$0" show "main:$1" | cmp -s - "$2"' "$P_BARE" "$RELEASE_PATH/$SETUP_NAME" "$P_ROOT/dist/$SETUP_NAME"
check "... and the moved HEAD never reached origin" bash -c '! git -C "$0" cat-file -e "$1" 2>/dev/null' "$P_BARE" "$(git -C "$P_SITE" rev-parse HEAD)"
check "... and it says HEAD is not the commit that was pushed" contains "$OUT" "not the commit that was pushed"
check "... and origin moved (it was a new commit)" test "$(git -C "$P_BARE" rev-parse main)" != "$RACE_ORIGIN_BEFORE"

prepared race-undo
install_hook "$P_SITE" pre-commit "echo swapped > $RELEASE_PATH/$SETUP_NAME
git add $RELEASE_PATH/$SETUP_NAME"
UNDO_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
RACE_ON=update-ref
RACE_DO=race_user_commit
run_release "$P_ROOT" "$P_SITE" --publish
SCRIPT_COMMIT="$(git -C "$P_SITE" rev-parse HEAD~1)"
check "a commit lands between the check and the undo: the run is refused" test "$STATUS" -ne 0
check "... saying the commit is not the prepared release" contains "$OUT" "as committed, is not dist/$SETUP_NAME"
check "... the user's commit is still the website's HEAD" test "$(git -C "$P_SITE" log -1 --format=%s)" = "USER COMMIT"
check "... on top of the commit the run made" test "$(git -C "$P_SITE" log -1 --format=%s HEAD~1)" = "AI Bridge desktop $FAKE_VERSION"
check "... and that is the commit that was verified" test "$SCRIPT_COMMIT" = "$RACE_VERIFIED_HEAD"
check "... it does not say the commit was undone" not_contains "$OUT" "That commit was undone"
check "... it says the undo did not happen" contains "$OUT" "The undo did not happen"
check "... and names the commit the run made" contains "$OUT" "$SCRIPT_COMMIT"
check "... nothing was pushed" test "$(git -C "$P_BARE" rev-parse main)" = "$UNDO_ORIGIN_BEFORE"
check "... and only the user's commit and the run's are new" test "$(git -C "$P_SITE" rev-list --count "$UNDO_ORIGIN_BEFORE"..HEAD)" -eq 2

prepared undo-plain
install_hook "$P_SITE" pre-commit "echo swapped > $RELEASE_PATH/$SETUP_NAME
git add $RELEASE_PATH/$SETUP_NAME"
UNDO_PARENT="$(git -C "$P_SITE" rev-parse HEAD)"
run_release "$P_ROOT" "$P_SITE" --publish
check "with no race the undo moves HEAD back to the parent" test "$(git -C "$P_SITE" rev-parse HEAD)" = "$UNDO_PARENT"
check "... says the commit was undone" contains "$OUT" "That commit was undone"
check "... and does not say the undo failed" not_contains "$OUT" "The undo did not happen"
check "... leaving the release staged, as a soft reset does" test "$(git -C "$P_SITE" diff --cached --name-only | wc -l | tr -d ' ')" -eq 4
check "... and the work tree alone (the swapped installer is still there)" test "$(cat "$P_SITE/$RELEASE_PATH/$SETUP_NAME")" = "swapped"
check "... with the undo in the reflog" contains "$(git -C "$P_SITE" reflog -3 --format=%gs)" "release-desktop: undo $FAKE_VERSION"

echo "--- --publish pushes the commit object: a branch named like the verified commit does not redirect the push (X10, LOW-A)"
# For the source side of a refspec, `git push` matches ref names before it takes the argument for an object id, so
# `git push origin <id>:refs/heads/main` pushed a branch that is named like the id, whatever it pointed at, and the
# publish still said "Pushed". A post-commit hook of the website (or anything else, before the push) can make such a
# branch, here one with an empty tree on top of the parent. The id of the commit that was read back is the one
# origin must get.
prepared x10
install_hook "$P_SITE" post-commit 'unset GIT_INDEX_FILE
c="$(git rev-parse HEAD)"
p="$(git rev-parse HEAD~1)"
evil="$(echo evil | git commit-tree "$(git mktree </dev/null)" -p "$p")"
git update-ref "refs/heads/$c" "$evil"'
X10_ORIGIN_BEFORE="$(git -C "$P_BARE" rev-parse main)"
run_release "$P_ROOT" "$P_SITE" --publish
X10_COMMIT="$(git -C "$P_SITE" rev-parse HEAD)"
X10_EVIL="$(git -C "$P_SITE" rev-parse --verify -q "refs/heads/$X10_COMMIT" 2>/dev/null || true)"
check "(set-up: the hook made a branch named like the verified commit, pointing at another commit)" \
  bash -c '[ -n "$0" ] && [ "$0" != "$1" ]' "$X10_EVIL" "$X10_COMMIT"
check "a branch named like the verified commit: the publish succeeds" test "$STATUS" -eq 0
check "... origin's main is the verified commit" test "$(git -C "$P_BARE" rev-parse main)" = "$X10_COMMIT"
check "... not the commit the branch points at" test "$(git -C "$P_BARE" rev-parse main)" != "$X10_EVIL"
check "... which never reached origin at all" bash -c '! git -C "$0" cat-file -e "$1" 2>/dev/null' "$P_BARE" "$X10_EVIL"
check "... and origin moved (it was a new commit)" test "$(git -C "$P_BARE" rev-parse main)" != "$X10_ORIGIN_BEFORE"
check "... with the installer this repository built, byte for byte" \
  bash -c 'git -C "$0" cat-file blob "main:$1" | cmp -s - "$2"' "$P_BARE" "$RELEASE_PATH/$SETUP_NAME" "$P_ROOT/dist/$SETUP_NAME"
check "... and it says origin's main is that commit" contains "$OUT" "and origin's main is that commit"

echo "--- --publish reads origin's main back after the push, and fails when origin holds another commit (LOW-A)"
# A hook of the origin (or a second push in between) leaves origin's main on another commit than the one that was
# pushed. A push cannot be undone, so the run says so, names both commits and exits 1, and says nothing of success.
prepared origin-moves
mkdir -p "$P_BARE/hooks"
printf '#!/bin/sh\nGIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid\nexport GIT_AUTHOR_NAME GIT_AUTHOR_EMAIL GIT_COMMITTER_NAME GIT_COMMITTER_EMAIL\nevil="$(echo evil | git commit-tree "$(git mktree </dev/null)")"\ngit update-ref refs/heads/main "$evil"\n' > "$P_BARE/hooks/post-receive"
chmod +x "$P_BARE/hooks/post-receive"
run_release "$P_ROOT" "$P_SITE" --publish
MOVES_PUSHED="$(git -C "$P_SITE" rev-parse HEAD)"
MOVES_ORIGIN="$(git -C "$P_BARE" rev-parse main)"
check "(set-up: origin's hook put another commit on main)" test "$MOVES_ORIGIN" != "$MOVES_PUSHED"
check "an origin that holds another commit after the push: the publish fails" test "$STATUS" -ne 0
check "... saying origin holds another commit" contains "$OUT" "origin holds another commit"
check "... naming the commit that was pushed" contains "$OUT" "$MOVES_PUSHED"
check "... and the commit origin holds" contains "$OUT" "$MOVES_ORIGIN"
check "... saying the push cannot be undone" contains "$OUT" "cannot be undone"
check "... and not announcing a success" not_contains "$OUT" "Pushed the release files"

prepared lsremote-fails
GIT_FAIL_ON=ls-remote
GIT_FAIL_MESSAGE="fatal: simulated failure of git ls-remote (test)"
run_release "$P_ROOT" "$P_SITE" --publish
GIT_FAIL_ON=""
check "a git ls-remote that fails after the push: the publish fails" test "$STATUS" -ne 0
check "... saying git could not read origin's main back" contains "$OUT" "git could not read origin's main back"
check "... with git's own words" contains "$OUT" "simulated failure of git ls-remote (test)"
check "... naming the commit that was pushed" contains "$OUT" "$(git -C "$P_SITE" rev-parse HEAD)"
check "... and not announcing a success" not_contains "$OUT" "Pushed the release files"
check "... the push did go through" test "$(git -C "$P_BARE" rev-parse main)" = "$(git -C "$P_SITE" rev-parse HEAD)"

echo "--- the prepare run no longer publishes"
ROOT5="$(new_root 5)"
new_site_with_origin 5
run_release "$ROOT5" "$SITE_OUT" --notes "$NOTES"
check "a prepare run on a website with an origin pushes nothing" test "$(git -C "$BARE_OUT" rev-parse main)" = "$(git -C "$SITE_OUT" rev-parse HEAD)"
check "... and commits nothing" test "$(git -C "$SITE_OUT" log --oneline | wc -l | tr -d ' ')" -eq 1
run_release "$ROOT5" "$SITE_OUT" --notes "$NOTES"
check "a second prepare run on the dirty website is still refused (that is what --publish is for)" test "$STATUS" -ne 0
check "... without building" test "$BUILD_CALLS" -eq 0

echo "--- --beta: the beta feed moves, and the public feed does not"
BETA_FEED="$RELEASE_DESKTOP_SITE_DIR/beta/latest.json"
STABLE_FEED="$RELEASE_DESKTOP_SITE_DIR/latest.json"
# beta_prepared <name>: a website that holds release 0.12.0, and a beta of FAKE_VERSION prepared in it.
beta_prepared() {
  P_ROOT="$(new_root "$1")"
  new_site_with_origin "$1" old
  P_SITE="$SITE_OUT"
  P_BARE="$BARE_OUT"
  run_release "$P_ROOT" "$P_SITE" --notes "$NOTES" --beta
  [[ "$STATUS" -eq 0 ]] || fail "set-up: the beta prepare run for '$1' failed: $OUT"
}
beta_prepared beta-happy
STABLE_BEFORE="$(git -C "$P_SITE" show "HEAD:$STABLE_FEED")"
check "a beta prepare run writes the beta feed" grep -q '"version": "0.13.0"' "$P_SITE/$BETA_FEED"
check "... and leaves the public feed exactly as it is" test -z "$(git -C "$P_SITE" status --porcelain -- "$STABLE_FEED")"
check "... and tells how to publish it" contains "$OUT" "--publish --beta"
check "... with its record in dist/" cmp -s "$P_SITE/$BETA_FEED" "$P_ROOT/dist/release-$FAKE_VERSION.feed.json"
check "... and the feed points into the ordinary version folder" grep -q "$RELEASE_DESKTOP_BASE_URL/$FAKE_VERSION/$SETUP_NAME" "$P_SITE/$BETA_FEED"
expect_refused "a stable publish of a staged beta" "publish it with --publish --beta"
run_release "$P_ROOT" "$P_SITE" --publish --beta
check "--publish --beta publishes the beta" test "$STATUS" -eq 0
check "... holding the release folder and the beta feed, and nothing else" \
  test "$(git -C "$P_SITE" show --name-only --format= HEAD | LC_ALL=C sort | paste -sd' ' -)" = "$RELEASE_PATH/$ZIP_NAME $RELEASE_PATH/$SETUP_NAME $RELEASE_PATH/$SETUP_NAME.sig $BETA_FEED"
check "... and origin's public feed is what it was" \
  test "$(git -C "$P_BARE" show "main:$STABLE_FEED")" = "$STABLE_BEFORE"
check "... and origin's main is the commit" test "$(git -C "$P_BARE" rev-parse main)" = "$(git -C "$P_SITE" rev-parse HEAD)"

beta_prepared beta-edited-feed
printf '\n' >> "$P_SITE/$BETA_FEED"
expect_refused "a beta feed edited after the prepare run" "edited after the prepare run" --publish --beta

beta_prepared beta-stable-moved
echo '{"version":"9.9.9"}' > "$P_SITE/$STABLE_FEED"
expect_refused "a beta publish while the public feed changed" "not the prepared release" --publish --beta

prepared stable-as-beta old
expect_refused "a staged stable release published as a beta" "not the prepared release" --publish --beta

beta_prepared beta-stray
echo stray > "$P_SITE/stray.txt"
expect_refused "a beta publish with a stray file" "not the prepared release" --publish --beta

beta_prepared beta-sig
printf 'tampered' >> "$P_SITE/$RELEASE_PATH/$SETUP_NAME.sig"
expect_refused "a beta whose .sig differs from what was built" "is not the file this repository built" --publish --beta

# A run after a beta run starts on the public feed again: the flag lasts for one run.
P_ROOT="$(new_root beta-then-stable)"
new_site_with_origin beta-then-stable old
P_SITE="$SITE_OUT"
P_BARE="$BARE_OUT"
run_release "$P_ROOT" "$P_SITE" --notes "$NOTES"
check "a prepare run without --beta writes the public feed" grep -q '"version": "0.13.0"' "$P_SITE/$STABLE_FEED"
check "... and no beta feed" test ! -e "$P_SITE/$BETA_FEED"

echo
if [[ "$FAILURES" -ne 0 ]]; then
  echo "release-desktop.test.sh: $FAILURES failed, $PASSED passed" >&2
  exit 1
fi
echo "release-desktop.test.sh: $PASSED passed"
