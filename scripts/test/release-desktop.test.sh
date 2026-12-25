#!/usr/bin/env bash
# Tests of scripts/release-desktop.sh: the updater configuration checks and `release-desktop`, against
# temporary git repositories standing in for this one and a stand-in for GitHub (release_desktop_gh and
# release_desktop_fetch are replaced by functions that keep releases in a temporary folder). The
# function that runs the real build is replaced too, so nothing here builds, signs, needs a key or the
# network, and nothing reaches GitHub. Run: bash ./scripts/build.sh script-test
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

# A repository standing in for this one: an updater config, all of it committed.
new_root() {
  local root="$TMP/root-$1"
  mkdir -p "$root/desktop/src-tauri" "$root/dist"
  git -C "$root" init -q -b main
  git -C "$root" config core.autocrlf false
  printf '{ "plugins": { "updater": { "pubkey": "%s", "endpoints": ["%s"], "requireSignedVersion": true } } }\n' \
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IFRFU1QKUldUZXN0S2V5" "$RELEASE_DESKTOP_FEED_URL" \
    > "$root/$UPDATER_CONF_REL"
  printf 'dist/\ndesktop/target/\ndesktop/organization/\n' > "$root/.gitignore"
  git -C "$root" add -A
  git_quiet -C "$root" commit -m init
  echo "$root"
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

# The real one, before the stand-in below takes its name.
REAL_BUILD="$(declare -f release_desktop_build)"

# The stand-in for the real build. It leaves what the real one leaves in dist/, and writes a line into
# $TMP/calls (a run happens in a subshell, so a count in a variable would be lost). FAKE_SIGN=0 leaves no
# .sig; FAKE_SIG_COMMENT is the trusted comment of the .sig (by default it signs the version);
# FAKE_PROGRAM is what the built program holds (nothing: no program is left); FAKE_BUILD_COMMITS=1
# commits to the checkout meanwhile, as another session would.
release_desktop_build() {
  echo build >> "$TMP/calls"
  echo "installer bytes $FAKE_VERSION" > "$1/dist/ai-bridge-desktop-$FAKE_VERSION-windows-${FAKE_ARCH:-x64}-setup.exe"
  if [[ "${FAKE_SIGN:-1}" == 1 ]]; then
    fake_sig "${FAKE_SIG_COMMENT-$(good_comment "$FAKE_VERSION")}" > "$1/dist/ai-bridge-desktop-$FAKE_VERSION-windows-${FAKE_ARCH:-x64}-setup.exe.sig"
  fi
  if [[ -n "${FAKE_PROGRAM:-}" ]]; then
    mkdir -p "$1/desktop/target/release"
    printf 'MZ\0%s\0' "$FAKE_PROGRAM" > "$1/desktop/target/release/ai-bridge-desktop.exe"
  fi
  if [[ "${FAKE_BUILD_COMMITS:-0}" == 1 ]]; then git_quiet -C "$1" commit --allow-empty -m meanwhile; fi
}
unset CARGO_TARGET_DIR
# How the source commit compares with main of the source repository (identical, behind, ahead, diverged),
# or "missing": GitHub does not know the commit; GH_SOURCE_PRIVATE=1: its page needs an account.
GH_SOURCE_STATUS="identical"
GH_SOURCE_PRIVATE=""
FAKE_VERSION="0.13.0"

# ─── A stand-in for GitHub ──────────────────────────────────────────────────
# The releases of the releases repository are folders under $GH_STORE, r1, r2, ... (drafts can share a
# tag, so a folder is not named by its tag), each with the files tag, draft, prerelease (true or false),
# title, notes and assets/<name>; $GH_STORE/latest names the folder of the release marked Latest.
# The fake gh takes exactly the command lines the script uses and fails on any other, so a changed
# command line shows up here. Every call is written to $GH_STORE/log.
#   GH_FAIL_ON          a gh subcommand (create, view, download, edit, upload, delete) that fails
#   GH_PARTIAL_CREATE=1 `release create` makes the draft with its first file only, then fails
#   GH_TAMPER           a file name whose bytes GitHub stores changed
#   GH_NO_LATEST=1      `release edit --latest` publishes, but GitHub does not move Latest
#   GH_SERVE_TAMPER=1   the public addresses serve other bytes than what was stored
#   GH_VISIBILITY, GH_EMPTY, GH_NO_REPO   what `repo view` says
GH_STORE=""
GH_FAIL_ON=""
GH_PARTIAL_CREATE=""
GH_TAMPER=""
GH_NO_LATEST=""
GH_SERVE_TAMPER=""
GH_VISIBILITY="PUBLIC"
GH_EMPTY="false"
GH_NO_REPO=""
GH_FIRST_COMMIT="$(printf '%040d' 1)"
GH_TREE="$(printf 'a%.0s' {1..40})"
RELEASE_DESKTOP_READBACK_TRIES=2
RELEASE_DESKTOP_READBACK_WAIT=0

new_github() { # new_github <name>: an empty releases repository
  GH_STORE="$TMP/github-$1"
  mkdir -p "$GH_STORE"
  : > "$GH_STORE/log"
}

# gh_folder <tag>: the folder of the last release with that tag; nothing, and status 1, when there is none.
gh_folder() {
  local dir found=""
  for dir in "$GH_STORE"/r*; do
    if [[ -f "$dir/tag" && "$(cat "$dir/tag")" == "$1" ]]; then found="$dir"; fi
  done
  [[ -n "$found" ]] && echo "$found"
}

# gh_add <tag> <draft> <prerelease> <file...>: a release, as GitHub keeps it. Prints its folder.
gh_add() {
  local tag="$1" draft="$2" prerelease="$3" next dir file
  shift 3
  next=$(( $(cat "$GH_STORE/next" 2>/dev/null || echo 0) + 1 ))
  echo "$next" > "$GH_STORE/next"
  dir="$GH_STORE/r$next"
  mkdir -p "$dir/assets"
  echo "$tag" > "$dir/tag"
  echo "$draft" > "$dir/draft"
  echo "$prerelease" > "$dir/prerelease"
  gh_head > "$dir/target"
  for file in "$@"; do
    cp "$file" "$dir/assets/${file##*/}"
    if [[ -n "$GH_TAMPER" && "${file##*/}" == "$GH_TAMPER" ]]; then echo "tampered" >> "$dir/assets/${file##*/}"; fi
  done
  echo "$dir"
}

# gh_seed <tag> <draft> <prerelease> [latest]: a release made by hand, with files of its own.
gh_seed() {
  local dir
  mkdir -p "$TMP/seed/$1"
  echo "installer of $1" > "$TMP/seed/$1/ai-bridge-desktop-${1#v}-windows-x64-setup.exe"
  echo '{"version":"'"${1#v}"'"}' > "$TMP/seed/$1/latest.json"
  dir="$(gh_add "$1" "$2" "$3" "$TMP/seed/$1/ai-bridge-desktop-${1#v}-windows-x64-setup.exe" "$TMP/seed/$1/latest.json")"
  if [[ "${4:-}" == latest ]]; then echo "${dir##*/}" > "$GH_STORE/latest"; fi
}

# gh_state: everything GitHub holds, as text: what a refused run must not change.
gh_state() {
  local dir file
  for dir in "$GH_STORE"/r*; do
    [[ -d "$dir" ]] || continue
    echo "${dir##*/} $(cat "$dir/tag") draft=$(cat "$dir/draft") prerelease=$(cat "$dir/prerelease")"
    for file in "$dir"/assets/*; do
      if [[ -f "$file" ]]; then echo "  ${file##*/} $(cksum < "$file")"; fi
    done
  done
  echo "latest=$(cat "$GH_STORE/latest" 2>/dev/null)"
}

# gh_head: the head of the releases repository's default branch, main. $GH_STORE/commits holds one line a
# commit made through the API: its id, its parent and its message.
gh_head() { cat "$GH_STORE/head" 2>/dev/null || echo "$GH_FIRST_COMMIT"; }

gh_fail_if() { # gh_fail_if <subcommand>: fail as gh does when the network or the API fails
  if [[ "$GH_FAIL_ON" == "$1" ]]; then
    echo "HTTP 502: Bad Gateway (fake)" >&2
    return 0
  fi
  return 1
}

release_desktop_gh() {
  echo "gh $*" >> "$GH_STORE/log"
  case "${1:-} ${2:-}" in
    "repo view")
      if [[ "$*" != "repo view $RELEASE_DESKTOP_REPO --json visibility,isEmpty --jq .visibility + \" \" + (.isEmpty | tostring)" ]]; then
        echo "fake gh: unexpected command line: gh $*" >&2
        return 64
      fi
      if [[ "$GH_NO_REPO" == 1 ]]; then
        echo "GraphQL: Could not resolve to a Repository with the name '$RELEASE_DESKTOP_REPO'. (repository)" >&2
        return 1
      fi
      echo "$GH_VISIBILITY $GH_EMPTY"
      ;;
    "api --paginate")
      if [[ "$*" != "api --paginate repos/$RELEASE_DESKTOP_REPO/releases?per_page=100 --jq .[] | [.tag_name, (.draft | tostring), (.prerelease | tostring)] | @tsv" ]]; then
        echo "fake gh: unexpected command line: gh $*" >&2
        return 64
      fi
      if gh_fail_if list; then return 1; fi
      local dir
      for dir in "$GH_STORE"/r*; do
        if [[ -d "$dir" ]]; then printf '%s\t%s\t%s\n' "$(cat "$dir/tag")" "$(cat "$dir/draft")" "$(cat "$dir/prerelease")"; fi
      done
      ;;
    "api repos/"* | "api -X") gh_fake_api "${@:2}" ;;
    "release create") gh_fake_create "${@:3}" ;;
    "release view") gh_fake_view "${@:3}" ;;
    "release download") gh_fake_download "${@:3}" ;;
    "release edit") gh_fake_edit "${@:3}" ;;
    "release upload") gh_fake_upload "${@:3}" ;;
    "release delete") gh_fake_delete "${@:3}" ;;
    *)
      echo "fake gh: unexpected command line: gh $*" >&2
      return 64
      ;;
  esac
}

# gh_fake_api: the calls of release_desktop_dated_commit. GH_FAIL_ON=commit fails making the commit,
# GH_FAIL_ON=branch moving the branch (as a push in between makes it fail).
gh_fake_api() {
  local repo="repos/$RELEASE_DESKTOP_REPO" all="$*" head sha message n
  head="$(gh_head)"
  case "$all" in
    "repos/$RELEASE_DESKTOP_SOURCE_REPO/compare/main..."*" --jq .status")
      if [[ "$GH_SOURCE_STATUS" == missing ]]; then echo "HTTP 404: Not Found (fake)" >&2; return 1; fi
      echo "$GH_SOURCE_STATUS"
      ;;
    "$repo --jq .default_branch") echo main ;;
    "$repo/commits/main --jq .sha + \" \" + .commit.tree.sha") echo "$head $GH_TREE" ;;
    "-X POST $repo/git/commits -f message=Release "*" -f tree=$GH_TREE -f parents[]=$head --jq .sha")
      if gh_fail_if commit; then return 1; fi
      n=$(( $(cat "$GH_STORE/commits" 2>/dev/null | wc -l) + 2 ))
      sha="$(printf '%040x' "$n")"
      message="${all#*-f message=}"
      echo "$sha $head ${message%% -f tree=*}" >> "$GH_STORE/commits"
      echo "$sha"
      ;;
    "-X PATCH $repo/git/refs/heads/main -f sha="*" -F force=false --silent")
      if gh_fail_if branch; then return 1; fi
      sha="${all#*-f sha=}"
      sha="${sha%% *}"
      if ! grep -q "^$sha $head " "$GH_STORE/commits" 2>/dev/null; then
        echo "HTTP 422: Update is not a fast forward (fake)" >&2
        return 1
      fi
      echo "$sha" > "$GH_STORE/head"
      ;;
    *)
      echo "fake gh: unexpected command line: gh api $*" >&2
      return 64
      ;;
  esac
}

gh_fake_repo() { # gh_fake_repo --repo <name>: the one repository
  [[ "$1" == --repo && "$2" == "$RELEASE_DESKTOP_REPO" ]] || { echo "fake gh: not --repo $RELEASE_DESKTOP_REPO: $*" >&2; return 64; }
}

gh_fake_create() {
  local tag="$1" draft=false prerelease=false latest="" title="" notes="" target="" dir files=()
  shift
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --repo) gh_fake_repo "$1" "$2" || return 64; shift ;;
      --target) target="$2"; shift ;;
      --draft) draft=true ;;
      --prerelease) prerelease=true ;;
      --latest=false) latest=false ;;
      --title) title="$2"; shift ;;
      --notes-file) notes="$(cat "$2")"; shift ;;
      --notes) notes="$2"; shift ;;
      -*) echo "fake gh: unexpected option $1" >&2; return 64 ;;
      *) files+=("$1") ;;
    esac
    shift
  done
  if gh_fail_if create; then return 1; fi
  if [[ -n "$(gh_folder "$tag")" && "$draft" == false ]]; then
    echo "HTTP 422: Validation Failed (tag_name already_exists)" >&2
    return 1
  fi
  if [[ "$GH_PARTIAL_CREATE" == 1 ]]; then
    gh_add "$tag" true "$prerelease" "${files[0]}" > /dev/null
    echo "HTTP 502: upload failed (fake)" >&2
    return 1
  fi
  dir="$(gh_add "$tag" "$draft" "$prerelease" "${files[@]}")"
  if [[ -n "$target" ]]; then echo "$target" > "$dir/target"; fi
  printf '%s' "$title" > "$dir/title"
  printf '%s' "$notes" > "$dir/notes"
  # GitHub's own choice when nothing is said: a published release that is not a prerelease is Latest.
  if [[ "$draft" == false && "$prerelease" == false && "$latest" != false ]]; then echo "${dir##*/}" > "$GH_STORE/latest"; fi
}

gh_fake_view() { # <tag> --repo R --json assets --jq .assets[].name
  local tag="$1" dir file
  gh_fake_repo "$2" "$3" || return 64
  if [[ "${*:4}" != "--json assets --jq .assets[].name" ]]; then echo "fake gh: unexpected view: $*" >&2; return 64; fi
  if gh_fail_if view; then return 1; fi
  dir="$(gh_folder "$tag")" || { echo "release not found" >&2; return 1; }
  for file in "$dir"/assets/*; do
    if [[ -f "$file" ]]; then echo "${file##*/}"; fi
  done
}

gh_fake_download() { # <tag> --repo R --dir D
  local tag="$1" dir
  gh_fake_repo "$2" "$3" || return 64
  [[ "$4" == --dir && $# -eq 5 ]] || { echo "fake gh: unexpected download: $*" >&2; return 64; }
  if gh_fail_if download; then return 1; fi
  dir="$(gh_folder "$tag")" || { echo "release not found" >&2; return 1; }
  mkdir -p "$5"
  cp "$dir"/assets/* "$5/"
}

gh_fake_edit() { # <tag> --repo R --draft=false (--latest | --latest=false)
  local tag="$1" dir
  gh_fake_repo "$2" "$3" || return 64
  [[ "$4" == --draft=false && $# -eq 5 && ( "$5" == --latest || "$5" == --latest=false ) ]] || { echo "fake gh: unexpected edit: $*" >&2; return 64; }
  if gh_fail_if edit; then return 1; fi
  dir="$(gh_folder "$tag")" || { echo "release not found" >&2; return 1; }
  echo false > "$dir/draft"
  if [[ "$5" == --latest && "$GH_NO_LATEST" != 1 ]]; then echo "${dir##*/}" > "$GH_STORE/latest"; fi
}

gh_fake_upload() { # <tag> <file> --repo R --clobber
  local tag="$1" file="$2" dir
  gh_fake_repo "$3" "$4" || return 64
  [[ "$5" == --clobber && $# -eq 5 ]] || { echo "fake gh: unexpected upload: $*" >&2; return 64; }
  if gh_fail_if upload; then return 1; fi
  dir="$(gh_folder "$tag")" || { echo "release not found" >&2; return 1; }
  cp "$file" "$dir/assets/${file##*/}"
}

gh_fake_delete() { # <tag> --repo R --yes
  local tag="$1" dir
  gh_fake_repo "$2" "$3" || return 64
  [[ "$4" == --yes && $# -eq 4 ]] || { echo "fake gh: unexpected delete: $*" >&2; return 64; }
  if gh_fail_if delete; then return 1; fi
  dir="$(gh_folder "$tag")" || { echo "release not found" >&2; return 1; }
  if [[ "$(cat "$GH_STORE/latest" 2>/dev/null)" == "${dir##*/}" ]]; then rm -f "$GH_STORE/latest"; fi
  rm -rf "$dir"
}

# The public addresses, as an installed app downloads them: no drafts, Latest for latest/download.
release_desktop_fetch() {
  local path="${1#"$RELEASE_DESKTOP_BASE_URL"/}" dir="" name="" rest
  echo "fetch $1" >> "$GH_STORE/log"
  if [[ "$1" == "$RELEASE_DESKTOP_SOURCE_URL/tree/"* && "$GH_SOURCE_PRIVATE" != 1 ]]; then
    echo "the page of the commit" > "$2"
    return 0
  fi
  case "$path" in
    latest/download/*)
      name="${path#latest/download/}"
      if [[ -f "$GH_STORE/latest" ]]; then dir="$GH_STORE/$(cat "$GH_STORE/latest")"; fi
      ;;
    download/*/*)
      rest="${path#download/}"
      name="${rest#*/}"
      dir="$(gh_folder "${rest%%/*}")" || dir=""
      ;;
  esac
  if [[ -z "$dir" || ! -f "$dir/assets/$name" || "$(cat "$dir/draft")" == true ]]; then
    echo "curl: (22) The requested URL returned error: 404" >&2
    return 22
  fi
  cp "$dir/assets/$name" "$2"
  if [[ "$GH_SERVE_TAMPER" == 1 ]]; then echo "served other bytes" >> "$2"; fi
}

# serves <url> <text>: the public address serves a file that holds the text. not_served <url>: it serves nothing.
serves() { release_desktop_fetch "$1" "$TMP/served" 2>/dev/null && grep -qF "$2" "$TMP/served"; }
not_served() { ! release_desktop_fetch "$1" "$TMP/served" 2>/dev/null; }

NOTES="$TMP/notes.md"
printf 'Faster start.\n\nFixes "quotes" and \\ backslashes.\n' > "$NOTES"

# run_release <root> [args...]: a run as build.sh makes it, under `set -e`, in a subshell. Output (both
# streams) in $OUT, status in $STATUS, and the builds it ran in $BUILD_CALLS.
run_release() {
  local root="$1"
  shift
  : > "$TMP/calls"
  (
    set -e
    release_desktop "$root" "$FAKE_VERSION" "$@"
  ) > "$TMP/release.out" 2>&1
  STATUS=$?
  OUT="$(cat "$TMP/release.out")"
  BUILD_CALLS="$(grep -c '^build$' "$TMP/calls")"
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
check "the example names the feed the release script writes" grep -q "\"$RELEASE_DESKTOP_FEED_URL\"" "$CONF"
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


echo "--- refusals (nothing is built, nothing reaches GitHub)"
export TAURI_SIGNING_PRIVATE_KEY="SECRET-KEY-MATERIAL-DO-NOT-PRINT"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="SECRET-PASSWORD-DO-NOT-PRINT"
unset TAURI_SIGNING_PRIVATE_KEY_PATH

new_github refusals
ROOT1="$(new_root 1)"

run_release "$ROOT1"
check "no --notes is refused" test "$STATUS" -ne 0
run_release "$ROOT1" --notes "$TMP/no-such-notes.md"
check "a missing notes file is refused" test "$STATUS" -ne 0
: > "$TMP/empty.md"
run_release "$ROOT1" --notes "$TMP/empty.md"
check "an empty notes file is refused" test "$STATUS" -ne 0
run_release "$ROOT1" --notes "$NOTES" --no-such-option
check "an unknown option is refused" test "$STATUS" -ne 0
mkdir -p "$TMP/old-website"
run_release "$ROOT1" "$TMP/old-website" --notes "$NOTES"
check "a website checkout, as the old command took one, is refused" test "$STATUS" -ne 0
check "... saying a release goes to GitHub" contains "$OUT" "a release goes to GitHub ($RELEASE_DESKTOP_REPO)"
check "... without building" test "$BUILD_CALLS" -eq 0

ROOT_UNTRACKED="$(new_root untracked)"
echo "x" > "$ROOT_UNTRACKED/stray-file.txt"
run_release "$ROOT_UNTRACKED" --notes "$NOTES"
check "untracked files in this repository are refused" test "$STATUS" -ne 0
check "... listing them" contains "$OUT" "stray-file.txt"
check "... without building" test "$BUILD_CALLS" -eq 0
rm "$ROOT_UNTRACKED/stray-file.txt"
echo "changed" >> "$ROOT_UNTRACKED/.gitignore"
run_release "$ROOT_UNTRACKED" --notes "$NOTES"
check "a changed file is refused" test "$STATUS" -ne 0
check "... saying to commit it" contains "$OUT" "changes that are not committed"
check "... without building" test "$BUILD_CALLS" -eq 0

(
  unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PATH
  run_release "$ROOT1" --notes "$NOTES"
  [[ "$STATUS" -ne 0 ]] && contains "$OUT" "TAURI_SIGNING_PRIVATE_KEY" && [[ "$BUILD_CALLS" -eq 0 ]]
) && pass || fail "no signing key is refused, without building"

ROOT_NOCONF="$(new_root noconf)"
git -C "$ROOT_NOCONF" rm -q --cached "$UPDATER_CONF_REL"
rm -f "$ROOT_NOCONF/$UPDATER_CONF_REL"
git_quiet -C "$ROOT_NOCONF" commit -m "no config"
run_release "$ROOT_NOCONF" --notes "$NOTES"
check "no tauri.updater.conf.json is refused" test "$STATUS" -ne 0
check "... pointing at the example" contains "$OUT" "tauri.updater.conf.json.example"
check "... without building" test "$BUILD_CALLS" -eq 0

ROOT_PLACEHOLDER="$(new_root placeholder)"
cp "$REPO/desktop/src-tauri/tauri.updater.conf.json.example" "$ROOT_PLACEHOLDER/$UPDATER_CONF_REL"
git -C "$ROOT_PLACEHOLDER" add -A
git_quiet -C "$ROOT_PLACEHOLDER" commit -m "placeholder key"
run_release "$ROOT_PLACEHOLDER" --notes "$NOTES"
check "a config whose key is still the placeholder is refused" test "$STATUS" -ne 0
check "... without building" test "$BUILD_CALLS" -eq 0
check "nothing so far asked GitHub anything" test ! -s "$GH_STORE/log"

# expect_prepare_refused <description> <fragment>: a prepare run on ROOT1 is refused for what GitHub says,
# before the build, and GitHub holds what it held.
expect_prepare_refused() {
  local before
  before="$(gh_state)"
  run_release "$ROOT1" --notes "$NOTES" "${@:3}"
  check "$1: refused" test "$STATUS" -ne 0
  check "$1: says why ($2)" contains "$OUT" "$2"
  check "$1: before the build" test "$BUILD_CALLS" = 0
  check "$1: GitHub holds what it held" test "$(gh_state)" = "$before"
}
for GH_SOURCE_STATUS in missing ahead diverged; do
  expect_prepare_refused "a commit that is not on the public main ($GH_SOURCE_STATUS)" "Push it there first"
done
GH_SOURCE_STATUS="identical"
GH_SOURCE_PRIVATE=1
expect_prepare_refused "a source that needs an account" "does not open without an account"
GH_SOURCE_PRIVATE=""
GH_NO_REPO=1
expect_prepare_refused "a releases repository that does not exist" "gh repo create $RELEASE_DESKTOP_REPO --public --add-readme"
GH_NO_REPO=""
GH_VISIBILITY=PRIVATE
expect_prepare_refused "a private releases repository" "must be public"
GH_VISIBILITY=PUBLIC
GH_EMPTY=true
expect_prepare_refused "a releases repository with no commit" "has no commit yet"
GH_EMPTY=false
GH_FAIL_ON=list
expect_prepare_refused "a listing of the releases that fails" "could not list the releases"
GH_FAIL_ON=""
new_github exists
gh_seed v0.13.0 false false latest
expect_prepare_refused "a version that is already released" "already has a release v0.13.0 (a published release)"
check "... and says to raise the version" contains "$OUT" "raise the version"
new_github exists-draft
gh_seed v0.13.0 true false
expect_prepare_refused "a version that has a draft" "already has a release v0.13.0 (a draft)"
check "... and says how to finish or delete it" contains "$OUT" "gh release delete v0.13.0 --repo $RELEASE_DESKTOP_REPO --yes"
new_github newer
gh_seed v0.14.0 false false latest
expect_prepare_refused "a version older than the latest release" "has a newer release, v0.14.0, than 0.13.0"
new_github newer-version-sort
gh_seed v0.9.0 false false
gh_seed v0.10.0 false false latest
FAKE_VERSION="0.9.5"
expect_prepare_refused "versions compare as versions (0.10.0 is newer than 0.9.5)" "has a newer release, v0.10.0, than 0.9.5"
FAKE_VERSION="0.13.0"
new_github newer-beta
gh_seed v0.14.0 false true
expect_prepare_refused "a beta older than the newest beta" "has a newer beta, v0.14.0, than 0.13.0" --beta

echo "--- a prepared release (nothing is uploaded)"
new_github prepare
gh_seed v0.12.0 false false latest
ROOT2="$(new_root 2)"
GH_BEFORE="$(gh_state)"
run_release "$ROOT2" --notes "$NOTES"
check "a prepare run succeeds" test "$STATUS" -eq 0
check "... built once" test "$BUILD_CALLS" = 1
SETUP="ai-bridge-desktop-$FAKE_VERSION-windows-x64-setup.exe"
RECORD="$ROOT2/dist/release-$FAKE_VERSION.feed.json"
check "the feed is written into dist/ as the record" test -f "$RECORD"
check "... and no beta record" test ! -e "$ROOT2/dist/release-$FAKE_VERSION.beta.feed.json"
check "the setup, .sig and source link are in dist/" test -f "$ROOT2/dist/$SETUP" -a -f "$ROOT2/dist/$SETUP.sig" -a -f "$ROOT2/dist/ai-bridge-desktop-$FAKE_VERSION-source.txt"
ROOT2_HEAD="$(git -C "$ROOT2" rev-parse HEAD)"
check "... the link names the commit it was built from" \
  grep -qx "    https://github.com/Birkankader/ai-bridge-desktop/tree/$ROOT2_HEAD" "$ROOT2/dist/ai-bridge-desktop-$FAKE_VERSION-source.txt"
check "... and its download" \
  grep -qx "    https://github.com/Birkankader/ai-bridge-desktop/archive/$ROOT2_HEAD.zip" "$ROOT2/dist/ai-bridge-desktop-$FAKE_VERSION-source.txt"
check "... and no source is packed" test -z "$(find "$ROOT2/dist" -name '*.zip')"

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
assert platform["url"] == "https://github.com/Birkankader/ai-bridge-releases/releases/download/v0.13.0/ai-bridge-desktop-0.13.0-windows-x64-setup.exe", platform["url"]
'
resolve_python
"${PYTHON[@]}" -c "$FEED_CHECK" "$RECORD" "$(tr -d '[:space:]' < "$ROOT2/dist/$SETUP.sig")" 2>"$TMP/feed-check.err" && pass \
  || fail "the record has the shape Tauri's static feed needs: $(cat "$TMP/feed-check.err")"
check "GitHub holds what it held" test "$(gh_state)" = "$GH_BEFORE"
check "... and was only read" bash -c '! grep -Eq "release (create|edit|upload|delete)" "$0"' "$GH_STORE/log"
check "it printed what it wrote" contains "$OUT" "release-$FAKE_VERSION.feed.json"
check "... that nothing was uploaded" contains "$OUT" "Nothing was uploaded"
check "... and how to publish it" contains "$OUT" "bash ./scripts/build.sh release-desktop --publish"
check "the key and its password are never printed" not_contains "$OUT" "SECRET-"

echo "--- a build that was not signed, and an architecture the feed has no name for"
new_github builds
ROOT3="$(new_root 3)"
echo "an earlier run's record" > "$ROOT3/dist/release-$FAKE_VERSION.feed.json"
echo "an earlier run's beta record" > "$ROOT3/dist/release-$FAKE_VERSION.beta.feed.json"
FAKE_SIGN=0 run_release "$ROOT3" --notes "$NOTES"
check "an installer without a .sig is refused" test "$STATUS" -ne 0
check "... and an earlier run's records are not left to be mistaken for this one's" \
  test ! -e "$ROOT3/dist/release-$FAKE_VERSION.feed.json" -a ! -e "$ROOT3/dist/release-$FAKE_VERSION.beta.feed.json"
FAKE_SIG_COMMENT="$(printf 'timestamp:1700000000\tfile:setup.exe')" run_release "$ROOT3" --notes "$NOTES"
check "an installer whose .sig does not carry the version is refused" test "$STATUS" -ne 0
check "... saying the signature does not sign the version" contains "$OUT" "does not sign version $FAKE_VERSION"
check "... and no record is written" test ! -e "$ROOT3/dist/release-$FAKE_VERSION.feed.json"
FAKE_SIG_COMMENT="$(printf 'timestamp:1700000000\tversion:0.12.0\tversion:0.13.0')" run_release "$ROOT3" --notes "$NOTES"
check "an installer whose .sig carries two version fields is refused (I3)" test "$STATUS" -ne 0
check "... saying it must carry exactly one" contains "$OUT" "must carry exactly one, version:$FAKE_VERSION"
FAKE_SIG_COMMENT="$(good_comment 0.12.0)" run_release "$ROOT3" --notes "$NOTES"
check "an installer signed for another version is refused" test "$STATUS" -ne 0
check "... saying which version the signature carries" contains "$OUT" "carries version:0.12.0"
FAKE_ARCH=arm64 run_release "$ROOT3" --notes "$NOTES"
check "arm64 is the windows-aarch64 platform" grep -q '"windows-aarch64"' "$ROOT3/dist/release-$FAKE_VERSION.feed.json"
rm -f "$ROOT3/dist/"*arm64*
ROOT4="$(new_root 4)"
FAKE_ARCH=ia32 run_release "$ROOT4" --notes "$NOTES"
check "an unknown architecture is refused" test "$STATUS" -ne 0
check "... and no record is written" test ! -e "$ROOT4/dist/release-$FAKE_VERSION.feed.json"
check "GitHub was only read by all of them" bash -c '! grep -Eq "release (create|edit|upload|delete)" "$0"' "$GH_STORE/log"

echo "--- a release carries no organization"
check "the real build is made for none" contains "$REAL_BUILD" "AI_BRIDGE_ORGANIZATION=none bash"
new_github organization
ROOT5="$(new_root 5)"
mkdir -p "$ROOT5/desktop/organization/agents"
printf '# Acme\r\nAI_BRIDGE_ORG_GATEWAY=https://gateway.acme.example/api/v1\r\nAI_BRIDGE_ORG_JIRA_URL=\r\nAI_BRIDGE_ORG_BUG_REPORT_TO=reports@acme.example\r\nAI_BRIDGE_ORG_MODEL=Acme-Large\r\n' \
  > "$ROOT5/desktop/organization/organization.env"
echo "# Acme" > "$ROOT5/desktop/organization/agents/acme-build.md"
FAKE_PROGRAM="nothing of theirs, Acme-Large" run_release "$ROOT5" --notes "$NOTES"
check "a program that carries nothing of it is prepared" test "$STATUS" -eq 0
for found in "AI_BRIDGE_ORG_GATEWAY https://gateway.acme.example/other" "AI_BRIDGE_ORG_BUG_REPORT_TO to:reports@acme.example" "agents/acme-build.md the acme-build agent"; do
  FAKE_PROGRAM="${found#* }" run_release "$ROOT5" --notes "$NOTES"
  check "a program that carries ${found%% *} is refused" test "$STATUS" -ne 0
  check "... naming the entry" contains "$OUT" "  ${found%% *}"
  check "... not its value" not_contains "$OUT" "acme.example"
  check "... and nothing is prepared" test ! -e "$ROOT5/dist/release-$FAKE_VERSION.feed.json" -a ! -e "$ROOT5/dist/ai-bridge-desktop-$FAKE_VERSION-source.txt"
done
rm -r "$ROOT5/desktop/target"
run_release "$ROOT5" --notes "$NOTES"
check "a build that left no program to look into is refused" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "left no program"
rm -r "$ROOT5/desktop/organization"
FAKE_BUILD_COMMITS=1 run_release "$ROOT5" --notes "$NOTES"
check "a checkout that moved during the build is refused" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "while the program was built"
check "... and nothing is prepared" test ! -e "$ROOT5/dist/release-$FAKE_VERSION.feed.json"

echo "--- prepare, review, then publish exactly what was prepared"
SETUP_NAME="ai-bridge-desktop-$FAKE_VERSION-windows-x64-setup.exe"
SOURCE_NAME="ai-bridge-desktop-$FAKE_VERSION-source.txt"
RECORD_NAME="release-$FAKE_VERSION.feed.json"
TAG="v$FAKE_VERSION"

# prepared <name> [--beta]: a root, a releases repository that holds release 0.12.0 (Latest), and a
# release (or with --beta a beta) of FAKE_VERSION prepared in the root. Sets P_ROOT.
prepared() {
  P_ROOT="$(new_root "$1")"
  new_github "$1"
  gh_seed v0.12.0 false false latest
  run_release "$P_ROOT" --notes "$NOTES" "${@:2}"
  [[ "$STATUS" -eq 0 ]] || fail "set-up: the prepare run for '$1' failed: $OUT"
}

# expect_refused <description> <fragment of the reason> [publish args...]: a --publish run on P_ROOT (the
# defect is already applied) is refused with that reason, builds nothing and changes nothing on GitHub.
expect_refused() {
  local description="$1" fragment="$2" before head
  shift 2
  local args=("$@")
  [[ ${#args[@]} -gt 0 ]] || args=(--publish)
  before="$(gh_state)"
  head="$(gh_head)"
  run_release "$P_ROOT" "${args[@]}"
  check "$description: refused" test "$STATUS" -ne 0
  check "$description: says why ($fragment)" contains "$OUT" "$fragment"
  check "$description: nothing built" test "$BUILD_CALLS" = 0
  check "$description: GitHub holds what it held" test "$(gh_state)" = "$before"
  check "$description: no commit was made" test "$(gh_head)" = "$head"
}

# gh_line <pattern>: the number of the first line of the gh log that matches, 0 when none.
gh_line() { grep -n -m1 -E "$1" "$GH_STORE/log" | cut -d: -f1 || true; }

prepared happy
SAVED_KEY="$TAURI_SIGNING_PRIVATE_KEY"
unset TAURI_SIGNING_PRIVATE_KEY
: > "$GH_STORE/log"
HEAD_BEFORE="$(gh_head)"
run_release "$P_ROOT" --publish
export TAURI_SIGNING_PRIVATE_KEY="$SAVED_KEY"
check "--publish publishes what the prepare run left" test "$STATUS" -eq 0
check "... without building, and with no signing key" test "$BUILD_CALLS" = 0
check "... and says what it publishes" contains "$OUT" "$SETUP_NAME"
HAPPY="$(gh_folder "$TAG")"
check "the release $TAG exists" test -n "$HAPPY"
check "... published" test "$(cat "$HAPPY/draft")" = false
check "... not a prerelease" test "$(cat "$HAPPY/prerelease")" = false
check "... and marked Latest, which moves the public feed" test "$(cat "$GH_STORE/latest")" = "${HAPPY##*/}"
check "... titled for the version" test "$(cat "$HAPPY/title")" = "AI Bridge $FAKE_VERSION"
check "... with the notes and the link to the source as its text" \
  test "$(cat "$HAPPY/notes")" = "$(printf 'Faster start.\n\nFixes "quotes" and \\ backslashes.\n\nFree software under the GNU AGPL v3. The source of this version: %s' "$RELEASE_DESKTOP_SOURCE_URL/tree/$(git -C "$P_ROOT" rev-parse HEAD)")"
check "... which the feed's notes do not have" not_contains "$(cat "$HAPPY/assets/latest.json")" "AGPL"
check "... holding the installer, .sig, source link and latest.json, and nothing else" \
  test "$(ls "$HAPPY/assets" | LC_ALL=C sort | paste -sd' ' -)" = "$SOURCE_NAME $SETUP_NAME $SETUP_NAME.sig latest.json"
check "... the installer byte for byte the one built here" cmp -s "$HAPPY/assets/$SETUP_NAME" "$P_ROOT/dist/$SETUP_NAME"
check "... and latest.json byte for byte the record" cmp -s "$HAPPY/assets/latest.json" "$P_ROOT/dist/$RECORD_NAME"
check "it was made a draft first" test "$(gh_line 'release create .* --draft')" -gt 0
check "... downloaded back before it was published" \
  test "$(gh_line 'release download')" -gt 0 -a "$(gh_line 'release download')" -lt "$(gh_line 'release edit .* --draft=false --latest$')"
check "... and read back from the public addresses after" \
  test "$(gh_line "^fetch $RELEASE_DESKTOP_FEED_URL")" -gt "$(gh_line 'release edit')"
check "it says the release is live" contains "$OUT" "Release $FAKE_VERSION is live"
check "its tag is on a commit of its own, which GitHub dates the release by" test "$(cat "$HAPPY/target")" != "$HEAD_BEFORE"
check "... the head of main, moved forward to it" test "$(cat "$HAPPY/target")" = "$(gh_head)"
check "... made on the old head for this tag, changing no file" \
  grep -qx "$(cat "$HAPPY/target") $HEAD_BEFORE Release $TAG" "$GH_STORE/commits"
check "... and made before the draft" test "$(gh_line 'api -X POST .*/git/commits')" -gt 0 -a "$(gh_line 'api -X POST .*/git/commits')" -lt "$(gh_line 'release create')"
check "... the draft naming it" test "$(gh_line "release create $TAG .* --target $(cat "$HAPPY/target") ")" -gt 0
check "... and main moved only forward" test "$(gh_line 'api -X PATCH .*/git/refs/heads/main -f sha=.* -F force=false --silent$')" -gt 0
check "the older release is still there" test -n "$(gh_folder v0.12.0)"
check "the key and its password are never printed" not_contains "$OUT" "SECRET-"

: > "$GH_STORE/log"
run_release "$P_ROOT" --publish
check "publishing the same release again finishes without changing it" test "$STATUS" -eq 0
check "... saying it was published already" contains "$OUT" "was published already"
check "... with no new draft and no edit" bash -c '! grep -Eq "release (create|edit|delete)" "$0"' "$GH_STORE/log"
check "... and no new commit" bash -c '! grep -q "^gh api -X" "$0"' "$GH_STORE/log"

# A second release: Latest moves to it, and the first stays.
FAKE_VERSION="0.14.0"
run_release "$P_ROOT" --notes "$NOTES"
check "a second release prepares" test "$STATUS" -eq 0
run_release "$P_ROOT" --publish
check "... and publishes" test "$STATUS" -eq 0
check "... as Latest" test "$(cat "$GH_STORE/latest")" = "$(basename "$(gh_folder v0.14.0)")"
check "... keeping the first release" test -n "$(gh_folder v0.13.0)"
check "... on a commit of its own, after the first release's" \
  grep -qx "$(cat "$(gh_folder v0.14.0)/target") $(cat "$(gh_folder v0.13.0)/target") Release v0.14.0" "$GH_STORE/commits"
FAKE_VERSION="0.13.0"

echo "--- --publish refuses, and changes nothing"
P_ROOT="$(new_root nothing)"
new_github nothing
expect_refused "a dist/ with nothing prepared" "Nothing is prepared for $FAKE_VERSION"

prepared notes
expect_refused "--notes together with --publish" "--notes is for the prepare run" --publish --notes "$NOTES"

prepared wrong-version
FAKE_VERSION="0.14.0"
expect_refused "a release prepared for another version than desktop/Cargo.toml's" "Nothing is prepared for 0.14.0"
FAKE_VERSION="0.13.0"

prepared no-sig
rm "$P_ROOT/dist/$SETUP_NAME.sig"
expect_refused "a dist/ without the .sig" "$SETUP_NAME.sig does not exist"

prepared no-source
rm "$P_ROOT/dist/$SOURCE_NAME"
expect_refused "a dist/ without the link to the source" "$SOURCE_NAME does not exist"

prepared changed-source
sed -i 's|/tree/[0-9a-f]*|/tree/0000000000000000000000000000000000000000|' "$P_ROOT/dist/$SOURCE_NAME"
expect_refused "a source link changed after the prepare run" "is not the link to the source"

prepared source-gone
GH_SOURCE_STATUS="missing"
expect_refused "a source commit that is not public any more" "Push it there first"
GH_SOURCE_STATUS="identical"

prepared no-setup
rm "$P_ROOT/dist/$SETUP_NAME"
expect_refused "a dist/ without the installer" "holds 0"

prepared two-setups
echo "another" > "$P_ROOT/dist/ai-bridge-desktop-$FAKE_VERSION-windows-arm64-setup.exe"
expect_refused "a dist/ with two installers of the version" "exactly one ai-bridge-desktop-$FAKE_VERSION-windows-<arch>-setup.exe, and holds 2"

prepared both-records
cp "$P_ROOT/dist/$RECORD_NAME" "$P_ROOT/dist/release-$FAKE_VERSION.beta.feed.json"
expect_refused "a dist/ with records for both channels" "for both channels"

prepared as-beta --beta
expect_refused "a beta published as a stable release" "was prepared as a beta"
check "... naming the command that publishes it" contains "$OUT" "release-desktop --publish --beta"

prepared as-stable
expect_refused "a stable release published as a beta" "was prepared as a stable release" --publish --beta

prepared newer-exists
gh_seed v0.14.0 false false latest
expect_refused "a release when a newer one is published" "has a newer release, v0.14.0, than 0.13.0"

prepared exists-as-beta
gh_seed v0.13.0 false true
expect_refused "a version that exists as a beta" "already has a release v0.13.0, a published beta"

prepared exists-other-bytes
gh_seed v0.13.0 false false
expect_refused "a published release that holds other files" "must hold exactly these files"
check "... saying it is never replaced" contains "$OUT" "a release that exists is never replaced"

prepared two-drafts
gh_seed v0.13.0 true false
gh_seed v0.13.0 true false
expect_refused "two drafts that share the tag" "has 2 releases tagged v0.13.0"

echo "--- --publish refuses a record that is not the feed the prepare run wrote (S2, I2)"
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
edit_record() { edit_feed "$P_ROOT/dist/$RECORD_NAME" "$1"; }

prepared s2-edited
edit_record "
for entry in d['platforms'].values():
    entry['url'] = 'https://evil.example/payload.exe'
    entry['signature'] = 'AAAA'
d['platforms']['darwin-aarch64'] = {'url': 'https://evil.example/mac.tar.gz', 'signature': 'BBBB'}
"
expect_refused "a record edited after the prepare run (url, signature, an added platform)" "is not the feed a prepare run writes"
check "... naming what is wrong with it" contains "$OUT" "darwin-aarch64"

prepared feed-version
edit_record "d['version'] = '0.12.9'"
expect_refused "a record for another version" "says version 0.12.9"

prepared feed-platform
edit_record "d['platforms']['darwin-aarch64'] = {'url': 'https://github.com/x', 'signature': 'BB'}"
expect_refused "a record with another platform added" "its platforms are [windows-x86_64, darwin-aarch64]"

prepared feed-url
edit_record "d['platforms']['windows-x86_64']['url'] = 'https://evil.example/payload.exe'"
expect_refused "a record whose url was changed" "url is \"https://evil.example/payload.exe\""

prepared feed-signature
edit_record "d['platforms']['windows-x86_64']['signature'] = 'AAAA'"
expect_refused "a record whose signature was changed" "signature is not the content of the installer .sig file"

prepared feed-entry-key
edit_record "d['platforms']['windows-x86_64']['extra'] = 1"
expect_refused "a record whose platform entry has another key" "must hold only a signature and a url"

prepared bad-feed
echo "not json" > "$P_ROOT/dist/$RECORD_NAME"
expect_refused "a record that is not the feed" "cannot be read as the update feed"

prepared shape-extra-key
edit_record "d['extra'] = 'x'"
expect_refused "a record with a top-level key the prepare run does not write" "its top-level keys are [version, notes, pub_date, platforms, extra]"

prepared shape-missing-key
edit_record "del d['notes']"
expect_refused "a record without \"notes\"" "its top-level keys are [version, pub_date, platforms]"

prepared shape-notes-object
edit_record "d['notes'] = {'en': 'Faster start.'}"
expect_refused "a record whose \"notes\" is an object" "its \"notes\" is not a string"

prepared shape-pub-date
edit_record "d['pub_date'] = 'yesterday'"
expect_refused "a record whose \"pub_date\" is not a date" "its \"pub_date\" is \"yesterday\""

prepared shape-table
# shape_problem <python statements>: what the feed check says about the prepared feed after the edit,
# nothing when it finds none.
SHAPE_URL="$(release_desktop_asset_url "$FAKE_VERSION" "$SETUP_NAME")"
shape_problem() {
  cp "$P_ROOT/dist/$RECORD_NAME" "$TMP/shape.json"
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
expect_refused "a .sig that signs no version" "does not sign version $FAKE_VERSION"

prepared sig-other-version
fake_sig "$(good_comment 0.12.0)" > "$P_ROOT/dist/$SETUP_NAME.sig"
expect_refused "a .sig of another version" "carries version:0.12.0"

prepared sig-two-versions
fake_sig "$(printf 'timestamp:1700000000\tversion:0.12.0\tversion:0.13.0')" > "$P_ROOT/dist/$SETUP_NAME.sig"
expect_refused "a .sig whose signed comment carries two version fields (I3)" "must carry exactly one, version:$FAKE_VERSION"

echo "--- --publish checks the draft before it publishes, and deletes only a draft of its own"
# expect_own_draft_dropped <description> <fragment>: the publish run fails with that reason, deletes the
# draft it made, and leaves GitHub as it was.
expect_own_draft_dropped() {
  local before
  before="$(gh_state)"
  run_release "$P_ROOT" --publish
  check "$1: fails" test "$STATUS" -ne 0
  check "$1: says why ($2)" contains "$OUT" "$2"
  check "$1: deletes its own draft" contains "$OUT" "The draft $TAG this run made was deleted"
  check "$1: GitHub holds what it held" test "$(gh_state)" = "$before"
  check "$1: nothing was published" bash -c '! grep -q "release edit" "$0"' "$GH_STORE/log"
}

prepared tamper-setup
GH_TAMPER="$SETUP_NAME"
expect_own_draft_dropped "an installer GitHub stored other bytes of" "these differ from dist/"
check "... naming the file" contains "$OUT" "  $SETUP_NAME"
GH_TAMPER=""

prepared tamper-feed
GH_TAMPER="latest.json"
expect_own_draft_dropped "a latest.json GitHub stored other bytes of" "latest.json"
GH_TAMPER=""

prepared partial-create
GH_PARTIAL_CREATE=1
expect_own_draft_dropped "a create whose upload broke off" "could not make release $TAG a draft"
GH_PARTIAL_CREATE=""

prepared download-fails
GH_FAIL_ON=download
expect_own_draft_dropped "a download back that fails" "could not download the files of release $TAG back"
GH_FAIL_ON=""

prepared view-fails
GH_FAIL_ON=view
expect_own_draft_dropped "a listing of the draft's files that fails" "could not list the files of release $TAG"
GH_FAIL_ON=""

prepared create-fails
GH_FAIL_ON=create
before_create="$(gh_state)"
run_release "$P_ROOT" --publish
check "a create that fails before anything is made: fails" test "$STATUS" -ne 0
check "... and says nothing was left" contains "$OUT" "No release $TAG was left"
check "... and GitHub holds what it held" test "$(gh_state)" = "$before_create"
GH_FAIL_ON=""

prepared commit-fails
GH_FAIL_ON=commit
before_create="$(gh_state)"
head_before="$(gh_head)"
run_release "$P_ROOT" --publish
check "a commit for the tag that cannot be made: fails" test "$STATUS" -ne 0
check "... saying so, and that nothing was uploaded" contains "$OUT" "could not make the commit for $TAG in $RELEASE_DESKTOP_REPO. Nothing was uploaded."
check "... with no draft" test "$(gh_state)" = "$before_create"
check "... and main where it was" test "$(gh_head)" = "$head_before"
GH_FAIL_ON=""

prepared branch-moved
GH_FAIL_ON=branch
before_create="$(gh_state)"
head_before="$(gh_head)"
run_release "$P_ROOT" --publish
check "a branch that cannot be moved to the commit (a push in between): fails" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "could not move main of $RELEASE_DESKTOP_REPO to the commit for $TAG"
check "... with no draft" test "$(gh_state)" = "$before_create"
check "... and main where it was" test "$(gh_head)" = "$head_before"
GH_FAIL_ON=""

prepared delete-fails
GH_TAMPER="$SETUP_NAME"
GH_FAIL_ON=delete
run_release "$P_ROOT" --publish
check "a draft of its own it cannot delete: fails" test "$STATUS" -ne 0
check "... says so and where to look" contains "$OUT" "could not be deleted, and nothing was published. Look at it yourself: gh release view $TAG"
check "... and the draft is still a draft" test "$(cat "$(gh_folder "$TAG")/draft")" = true
GH_TAMPER=""
GH_FAIL_ON=""

prepared leftover-draft
gh_seed v0.13.0 true false
LEFTOVER="$(gh_folder "$TAG")"
expect_refused "a leftover draft that holds other files" "must hold exactly these files"
check "... says how to delete it" contains "$OUT" "gh release delete $TAG --repo $RELEASE_DESKTOP_REPO --yes"
check "... and leaves it alone" test -d "$LEFTOVER"

echo "--- --publish after a run that stopped takes the release up where it was left"
prepared edit-fails
GH_FAIL_ON=edit
run_release "$P_ROOT" --publish
check "a publish that fails at the last step: fails" test "$STATUS" -ne 0
check "... says the draft is checked and how to finish" contains "$OUT" "publish again to finish"
check "... and leaves the checked draft" test "$(cat "$(gh_folder "$TAG")/draft")" = true
check "... which nobody can download yet" not_served "$(release_desktop_asset_url "$FAKE_VERSION" "$SETUP_NAME")"
GH_FAIL_ON=""
: > "$GH_STORE/log"
run_release "$P_ROOT" --publish
check "publishing again finishes" test "$STATUS" -eq 0
check "... taking the draft up, without a second one" bash -c '! grep -q "release create" "$0"' "$GH_STORE/log"
check "... after checking its files again" test "$(gh_line 'release download')" -gt 0
check "... and publishes it as Latest" test "$(cat "$GH_STORE/latest")" = "$(basename "$(gh_folder "$TAG")")"

prepared readback-tampered
GH_SERVE_TAMPER=1
run_release "$P_ROOT" --publish
check "a public feed that serves other bytes: fails" test "$STATUS" -ne 0
check "... saying what the address does not serve" contains "$OUT" "$RELEASE_DESKTOP_FEED_URL does not serve dist/$RECORD_NAME (asked $RELEASE_DESKTOP_READBACK_TRIES times)"
check "... and that it serves other bytes" contains "$OUT" "It serves other bytes"
check "... and that it takes nothing back" contains "$OUT" "This run takes nothing back"
check "... asking as many times as it is told" test "$(grep -c "^fetch $RELEASE_DESKTOP_FEED_URL" "$GH_STORE/log")" -eq "$RELEASE_DESKTOP_READBACK_TRIES"
GH_SERVE_TAMPER=""

prepared readback-latest
GH_NO_LATEST=1
run_release "$P_ROOT" --publish
check "a release GitHub did not make Latest: fails" test "$STATUS" -ne 0
check "... saying the public feed does not serve it" contains "$OUT" "$RELEASE_DESKTOP_FEED_URL does not serve dist/$RECORD_NAME"
GH_NO_LATEST=""

echo "--- --beta: the beta feed moves, and the public feed does not"
BETA_RECORD_NAME="release-$FAKE_VERSION.beta.feed.json"
prepared beta-happy --beta
check "a beta prepare run writes the beta record" test -f "$P_ROOT/dist/$BETA_RECORD_NAME"
check "... and no stable record" test ! -e "$P_ROOT/dist/$RECORD_NAME"
check "... and tells how to publish it" contains "$OUT" "release-desktop --publish --beta"
check "... with the installer of its own version in the feed" grep -q "$(release_desktop_asset_url "$FAKE_VERSION" "$SETUP_NAME")" "$P_ROOT/dist/$BETA_RECORD_NAME"
LATEST_BEFORE="$(cat "$GH_STORE/latest")"
run_release "$P_ROOT" --publish --beta
check "--publish --beta publishes the beta" test "$STATUS" -eq 0
BETA="$(gh_folder "$TAG")"
check "... as a published prerelease" test "$(cat "$BETA/draft")-$(cat "$BETA/prerelease")" = "false-true"
check "... titled as a beta" test "$(cat "$BETA/title")" = "AI Bridge $FAKE_VERSION (beta)"
check "... holding the installer, .sig and source link, and no feed of its own" \
  test "$(ls "$BETA/assets" | LC_ALL=C sort | paste -sd' ' -)" = "$SOURCE_NAME $SETUP_NAME $SETUP_NAME.sig"
check "... leaving Latest, and so the public feed, as it was" test "$(cat "$GH_STORE/latest")" = "$LATEST_BEFORE"
check "... and published without Latest" test "$(gh_line 'release edit .* --draft=false --latest=false$')" -gt 0
FEED_RELEASE="$(gh_folder "$RELEASE_DESKTOP_BETA_TAG")"
check "the release tagged beta was made" test -n "$FEED_RELEASE"
check "... a published prerelease" test "$(cat "$FEED_RELEASE/draft")-$(cat "$FEED_RELEASE/prerelease")" = "false-true"
check "... holding only latest.json, byte for byte the beta record" \
  test "$(ls "$FEED_RELEASE/assets")" = "latest.json" -a "$(cksum < "$FEED_RELEASE/assets/latest.json")" = "$(cksum < "$P_ROOT/dist/$BETA_RECORD_NAME")"
check "... and it was read back from the beta feed's public address" test "$(gh_line "^fetch $RELEASE_DESKTOP_BETA_FEED_URL")" -gt 0
check "the stable feed still serves 0.12.0" serves "$RELEASE_DESKTOP_FEED_URL" '"version":"0.12.0"'

# A second beta replaces the beta feed in the same release.
FAKE_VERSION="0.13.1"
run_release "$P_ROOT" --notes "$NOTES" --beta
check "a second beta prepares" test "$STATUS" -eq 0
: > "$GH_STORE/log"
run_release "$P_ROOT" --publish --beta
check "... and publishes" test "$STATUS" -eq 0
check "... replacing the beta feed with --clobber" test "$(gh_line "release upload $RELEASE_DESKTOP_BETA_TAG .*latest.json --repo $RELEASE_DESKTOP_REPO --clobber")" -gt 0
check "... in the one release tagged beta" test "$(grep -c "^beta\$" <(cat "$GH_STORE"/r*/tag))" -eq 1
check "... which now names 0.13.1" grep -q '"version": "0.13.1"' "$(gh_folder "$RELEASE_DESKTOP_BETA_TAG")/assets/latest.json"
# An older beta is never published over it.
FAKE_VERSION="0.13.0"
run_release "$P_ROOT" --publish --beta
check "publishing an older beta again is refused" test "$STATUS" -ne 0
check "... because a newer beta is out" contains "$OUT" "has a newer beta, v0.13.1, than 0.13.0"
check "... and the beta feed still names 0.13.1" grep -q '"version": "0.13.1"' "$(gh_folder "$RELEASE_DESKTOP_BETA_TAG")/assets/latest.json"

prepared beta-feed-draft --beta
gh_seed beta true true
run_release "$P_ROOT" --publish --beta
check "a release tagged beta that is a draft: the beta is published, the feed is not moved" test "$STATUS" -ne 0
check "... saying what is wrong with it" contains "$OUT" "must be one published prerelease, and it is a draft of a beta"
check "... and that the version is published" contains "$OUT" "v$FAKE_VERSION is published, and the beta feed is not moved yet"

prepared beta-upload-fails --beta
gh_seed beta false true
GH_FAIL_ON=upload
run_release "$P_ROOT" --publish --beta
check "a beta feed that cannot be replaced: fails" test "$STATUS" -ne 0
check "... saying to publish again" contains "$OUT" "could not replace the beta feed. v$FAKE_VERSION is published; publish again to finish"
GH_FAIL_ON=""
run_release "$P_ROOT" --publish --beta
check "... and publishing again finishes it" test "$STATUS" -eq 0
check "... with the beta feed moved" cmp -s "$(gh_folder "$RELEASE_DESKTOP_BETA_TAG")/assets/latest.json" "$P_ROOT/dist/$BETA_RECORD_NAME"

prepared beta-edited --beta
printf '\n' >> "$P_ROOT/dist/$BETA_RECORD_NAME"
edit_feed "$P_ROOT/dist/$BETA_RECORD_NAME" "d['platforms']['windows-x86_64']['url'] = 'https://evil.example/x.exe'"
expect_refused "a beta record edited after the prepare run" "is not the feed a prepare run writes" --publish --beta

# A run after a beta run is a stable run again: the flag lasts for one run.
P_ROOT="$(new_root beta-then-stable)"
new_github beta-then-stable
run_release "$P_ROOT" --notes "$NOTES" --beta
run_release "$P_ROOT" --notes "$NOTES"
check "a prepare run without --beta writes the stable record" test -f "$P_ROOT/dist/$RECORD_NAME"
check "... and removes the beta record of the same version" test ! -e "$P_ROOT/dist/$BETA_RECORD_NAME"

echo "--- build.sh: the old command line is refused before anything runs"
OUT="$(bash "$REPO/scripts/build.sh" release-desktop "$TMP/old-website" --notes "$NOTES" 2>&1)"
STATUS=$?
check "release-desktop <folder> is refused by build.sh" test "$STATUS" -ne 0
check "... saying a release goes to GitHub" contains "$OUT" "a release goes to GitHub"

echo
if [[ "$FAILURES" -ne 0 ]]; then
  echo "release-desktop.test.sh: $FAILURES failed, $PASSED passed" >&2
  exit 1
fi
echo "release-desktop.test.sh: $PASSED passed"
