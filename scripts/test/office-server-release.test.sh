#!/usr/bin/env bash
# Tests of scripts/release-office-server.sh (`office-server-release`) and of the installer it publishes,
# scripts/office-server/install.sh, against temporary git repositories standing in for this one and a
# stand-in for GitHub (release_desktop_gh and release_desktop_fetch are replaced by functions that keep
# releases in a temporary folder). The build is replaced too, so nothing here
# builds, needs Docker or the network, and nothing reaches GitHub. The installer itself installs only
# on x86-64 Linux; here it is checked for what it does before that. Run: bash ./scripts/build.sh script-test
#
# shellcheck disable=SC2015,SC2016
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
# shellcheck source=scripts/resolve-python.sh
source "$REPO/scripts/resolve-python.sh"
# shellcheck source=scripts/release-desktop.sh
source "$REPO/scripts/release-desktop.sh"
# shellcheck source=scripts/release-office-server.sh
source "$REPO/scripts/release-office-server.sh"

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

INSTALLER_SOURCE="$REPO/$OFFICE_RELEASE_INSTALLER_SOURCE"
FAKE_VERSION="0.81.0"

# A repository standing in for this one: the installer, all of it committed.
new_root() {
  local root="$TMP/root-$1"
  mkdir -p "$root/scripts/office-server"
  git -C "$root" init -q -b main
  git -C "$root" config core.autocrlf false
  cp "$INSTALLER_SOURCE" "$root/$OFFICE_RELEASE_INSTALLER_SOURCE"
  printf 'dist/\ndesktop/target/\n' > "$root/.gitignore"
  git -C "$root" add -A
  git_quiet -C "$root" commit -m init
  echo "$root"
}

# fake_program <file> <version>: the 20 bytes of an x86-64 ELF header, then the version text.
fake_program() {
  mkdir -p "$(dirname "$1")"
  printf '\177ELF\002\001\001\000\000\000\000\000\000\000\000\000\002\000\076\000' > "$1"
  printf 'the office server, ai-bridge-office-server %s\n' "$2" >> "$1"
}

# The stand-in for the build; it writes a line into $TMP/calls. FAKE_BUILT=0 leaves no program;
# FAKE_BUILT_VERSION is the version the program carries; FAKE_BUILD_COMMITS=1 commits to the checkout
# meanwhile, as another session would.
office_release_build() {
  echo build >> "$TMP/calls"
  if [[ "${FAKE_BUILT:-1}" == 1 ]]; then
    fake_program "$1/$OFFICE_RELEASE_BUILT" "${FAKE_BUILT_VERSION:-$FAKE_VERSION}"
  fi
  if [[ "${FAKE_BUILD_COMMITS:-0}" == 1 ]]; then git_quiet -C "$1" commit --allow-empty -m meanwhile; fi
}

# ─── A stand-in for GitHub ──────────────────────────────────────────────────
# As in release-desktop.test.sh: the releases are folders under $GH_STORE (r1, r2, ...) with tag, draft,
# prerelease, title, notes and assets/<name>; $GH_STORE/latest names the folder marked Latest. Only the
# command lines the scripts use are taken; every call is written to $GH_STORE/log.
#   GH_FAIL_ON          a subcommand (create, view, download, edit, upload, delete) that fails, or a call
#                       of the API: commit (make a commit), branch (move main to it), ref (read a
#                       tag's commit), move (move a tag)
#   GH_TAMPER           a file name whose bytes GitHub stores changed
#   GH_LATEST_ANYWAY=1  `release edit --latest=false` makes the release Latest all the same
#   GH_SOURCE_STATUS    how the source commit compares with main of the source repository (identical,
#                       behind, ahead, diverged), or "missing": GitHub does not know the commit
#   GH_SOURCE_PRIVATE=1 its page does not open without an account
GH_STORE=""
GH_FAIL_ON=""
GH_TAMPER=""
GH_LATEST_ANYWAY=""
GH_SOURCE_STATUS="identical"
GH_SOURCE_PRIVATE=""
RELEASE_DESKTOP_READBACK_TRIES=2
RELEASE_DESKTOP_READBACK_WAIT=0
GH_FIRST_COMMIT="$(printf '%040d' 1)"
GH_TREE="$(printf 'a%.0s' {1..40})"

new_github() {
  GH_STORE="$TMP/github-$1"
  mkdir -p "$GH_STORE"
  : > "$GH_STORE/log"
}

gh_folder() {
  local dir found=""
  for dir in "$GH_STORE"/r*; do
    if [[ -f "$dir/tag" && "$(cat "$dir/tag")" == "$1" ]]; then found="$dir"; fi
  done
  [[ -n "$found" ]] && echo "$found"
}

gh_add() { # gh_add <tag> <draft> <prerelease> <file...>: prints the folder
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

# gh_seed_app <version>: a published app release with its feed, marked Latest.
gh_seed_app() {
  local dir
  mkdir -p "$TMP/seed/v$1"
  echo '{"version":"'"$1"'"}' > "$TMP/seed/v$1/latest.json"
  dir="$(gh_add "v$1" false false "$TMP/seed/v$1/latest.json")"
  echo "${dir##*/}" > "$GH_STORE/latest"
}

# gh_seed <tag> <draft> <prerelease>: a release made by hand, with a file of its own.
gh_seed() {
  mkdir -p "$TMP/seed/$1"
  echo "made by hand: $1" > "$TMP/seed/$1/$OFFICE_RELEASE_INSTALLER"
  gh_add "$1" "$2" "$3" "$TMP/seed/$1/$OFFICE_RELEASE_INSTALLER" > /dev/null
}

# gh_head: the head of main in the releases repository. $GH_STORE/commits holds one line a commit made
# through the API: its id, its parent and its message. A release's tag points at the commit in its target.
gh_head() { cat "$GH_STORE/head" 2>/dev/null || echo "$GH_FIRST_COMMIT"; }

gh_fail_if() {
  if [[ "$GH_FAIL_ON" == "$1" ]]; then
    echo "HTTP 502: Bad Gateway (fake)" >&2
    return 0
  fi
  return 1
}

release_desktop_gh() {
  echo "gh $*" >> "$GH_STORE/log"
  case "${1:-} ${2:-}" in
    "repo view") echo "PUBLIC false" ;;
    "api --paginate")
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
    *) echo "fake gh: unexpected command line: gh $*" >&2; return 64 ;;
  esac
}

gh_fake_api() {
  local repo="repos/$RELEASE_DESKTOP_REPO" all="$*" head sha message tag dir n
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
    "$repo/git/ref/tags/"*" --jq .object.sha")
      if gh_fail_if ref; then return 1; fi
      tag="${all#"$repo/git/ref/tags/"}"
      tag="${tag%% *}"
      if ! dir="$(gh_folder "$tag")" || [[ "$(cat "$dir/draft")" == true ]]; then
        echo "HTTP 404: Not Found (fake)" >&2
        return 1
      fi
      cat "$dir/target"
      ;;
    "-X PATCH $repo/git/refs/tags/"*" -f sha="*" -F force=true --silent")
      if gh_fail_if move; then return 1; fi
      tag="${all#*"$repo/git/refs/tags/"}"
      tag="${tag%% *}"
      sha="${all#*-f sha=}"
      sha="${sha%% *}"
      if ! dir="$(gh_folder "$tag")" || [[ "$(cat "$dir/draft")" == true ]]; then
        echo "HTTP 404: Not Found (fake)" >&2
        return 1
      fi
      echo "$sha" > "$dir/target"
      ;;
    *) echo "fake gh: unexpected command line: gh api $all" >&2; return 64 ;;
  esac
}

gh_fake_repo() {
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

gh_fake_edit() { # <tag> --repo R --draft=false --latest=false
  local tag="$1" dir
  gh_fake_repo "$2" "$3" || return 64
  [[ "$4" == --draft=false && "$5" == --latest=false && $# -eq 5 ]] || { echo "fake gh: unexpected edit: $*" >&2; return 64; }
  if gh_fail_if edit; then return 1; fi
  dir="$(gh_folder "$tag")" || { echo "release not found" >&2; return 1; }
  echo false > "$dir/draft"
  if [[ "$GH_LATEST_ANYWAY" == 1 ]]; then echo "${dir##*/}" > "$GH_STORE/latest"; fi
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

# The public addresses: no drafts, Latest for latest/download.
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
}

# run_office <root> [args...]: a run as build.sh makes it, under `set -e`, in a subshell. Output in $OUT,
# status in $STATUS, the builds in $BUILD_CALLS.
run_office() {
  local root="$1"
  shift
  : > "$TMP/calls"
  (
    set -e
    office_release "$root" "$FAKE_VERSION" "$@"
  ) > "$TMP/run.out" 2>&1
  STATUS=$?
  OUT="$(cat "$TMP/run.out")"
  BUILD_CALLS="$(grep -c '^build$' "$TMP/calls")"
}

PROGRAM_NAME="ai-bridge-office-server-$FAKE_VERSION-linux-x64"
TAG="office-server-v$FAKE_VERSION"
gh_calls() { grep -c "^gh release $1" "$GH_STORE/log"; }

# ─── The installer of the repository ────────────────────────────────────────

echo "--- the installer in the repository"
check "it is bash that parses" bash -n "$INSTALLER_SOURCE"
check "it has exactly one empty OFFICE_VERSION line for the release to fill" \
  test "$(grep -c '^OFFICE_VERSION=""$' "$INSTALLER_SOURCE")" -eq 1
check "it has no carriage return" test "$(tr -cd '\r' < "$INSTALLER_SOURCE" | wc -c | tr -d ' ')" -eq 0
check "it downloads from the releases repository the release script publishes to" \
  grep -qF "DEFAULT_BASE_URL=\"$RELEASE_DESKTOP_BASE_URL/download\"" "$INSTALLER_SOURCE"
check "it names the address the release script puts the installer at" \
  grep -qF 'INSTALLER_URL="$DEFAULT_BASE_URL/office-server/install-office-server.sh"' "$INSTALLER_SOURCE"
check "... which is OFFICE_RELEASE_INSTALLER_URL" \
  test "$OFFICE_RELEASE_INSTALLER_URL" = "$RELEASE_DESKTOP_BASE_URL/download/office-server/install-office-server.sh"
check "it asks for the program by the name the release gives it" \
  grep -qF '$base/office-server-v$VERSION/$PROGRAM-$VERSION-linux-x64' "$INSTALLER_SOURCE"
check "its program name is the release's" grep -qx 'PROGRAM="ai-bridge-office-server"' "$INSTALLER_SOURCE"
check "it runs everything from one call on its last line, so a broken download runs nothing" \
  test "$(tail -n 1 "$INSTALLER_SOURCE")" = 'main "$@"'

# The server keeps only the admin password's salted hash in its file. The installer tells the two
# apart, so it shows a password one last time when an update hashes it, and never calls a hash one.
password_hashed_in() { # <folder>: the installer's own check, on the admin-password of that folder
  (
    DIR="$1"
    eval "$(sed -n '/^password_is_hashed() {$/,/^}$/p' "$INSTALLER_SOURCE")"
    password_is_hashed
  )
}
password_kept_itself_in() { ! password_hashed_in "$1"; }
mkdir -p "$TMP/password"
printf '%s\n' 'correct horse battery' > "$TMP/password/admin-password"
check "a file with the password itself is not a hash" password_kept_itself_in "$TMP/password"
printf '%s\n' '$pbkdf2-sha256$i=600000$c2FsdHNhbHRzYWx0c2FsdA$aGFzaA' > "$TMP/password/admin-password"
check "the line the server writes is one" password_hashed_in "$TMP/password"
rm -f "$TMP/password/admin-password"
check "no file is not one" password_kept_itself_in "$TMP/password"
check "it no longer says the admin page takes any user name (HTTP Basic is gone)" \
  test "$(grep -c 'any user name' "$INSTALLER_SOURCE")" -eq 0
check "it says how a forgotten password is replaced" \
  grep -qF 'Forgot the password:  write a new one into $DIR/admin-password, then $CTL restart' "$INSTALLER_SOURCE"
check "it puts the password back for the program from before when the new one did not come up" \
  grep -qF 'if [ -n "$OLD_PASSWORD" ] && password_is_hashed; then' "$INSTALLER_SOURCE"

INSTALLER_HOME="$TMP/installer-home"
mkdir -p "$INSTALLER_HOME"
run_installer() { # run_installer <installer> [args...]: with a HOME of its own
  OUT="$(HOME="$INSTALLER_HOME" bash "$@" 2>&1)"
  STATUS=$?
}
run_installer "$INSTALLER_SOURCE" --help
check "--help succeeds" test "$STATUS" -eq 0
check "... lists the options" contains "$OUT" "--from <file>"
check "... and says this copy names no version" contains "$OUT" "none named in this copy"
run_installer "$INSTALLER_SOURCE"
check "without a version or --from it is refused" test "$STATUS" -ne 0
check "... saying how to name one" contains "$OUT" "names no version: give --version <x.y.z>, or --from <file>"
run_installer "$INSTALLER_SOURCE" --purge
check "--purge without --uninstall is refused" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "--purge goes with --uninstall"
run_installer "$INSTALLER_SOURCE" --colour
check "an unknown option is refused" test "$STATUS" -ne 0
check "... naming it" contains "$OUT" "unknown option: --colour"
run_installer "$INSTALLER_SOURCE" --port
check "an option without its value is refused" contains "$OUT" "--port needs a value"
run_installer "$INSTALLER_SOURCE" --version 0.81
check "a version that is not x.y.z is refused" contains "$OUT" "'0.81' is not a version"
check "nothing was made in HOME by the refused runs" test -z "$(ls -A "$INSTALLER_HOME")"

echo "--- the installer with the version written in"
BAKED="$TMP/baked/$OFFICE_RELEASE_INSTALLER"
mkdir -p "$TMP/baked/scripts/office-server"
cp "$INSTALLER_SOURCE" "$TMP/baked/$OFFICE_RELEASE_INSTALLER_SOURCE"
check "the version is written in" office_release_write_installer "$TMP/baked" "$FAKE_VERSION" "$BAKED"
check "... into the one OFFICE_VERSION line" test "$(grep -c '^OFFICE_VERSION=' "$BAKED")" -eq 1
check "... as the version" grep -qx "OFFICE_VERSION=\"$FAKE_VERSION\"" "$BAKED"
check "... and nothing else changed" test "$(diff "$INSTALLER_SOURCE" "$BAKED" | grep -c '^[<>]')" -eq 2
run_installer "$BAKED" --help
check "its help names the version it installs" contains "$OUT" "installs version $FAKE_VERSION"
printf 'OFFICE_VERSION=""\n' >> "$TMP/baked/$OFFICE_RELEASE_INSTALLER_SOURCE"
OUT="$(office_release_write_installer "$TMP/baked" "$FAKE_VERSION" "$BAKED" 2>&1)"
STATUS=$?
check "a source with two empty OFFICE_VERSION lines is refused" test "$STATUS" -ne 0
check "... saying how many it has" contains "$OUT" "exactly one line OFFICE_VERSION=\"\" for the version to go in, and has 2"

echo "--- the program check"
not_program() { ! office_release_is_program "$@"; }
fake_program "$TMP/program" "$FAKE_VERSION"
check "an x86-64 ELF of the version passes" office_release_is_program "$TMP/program" "$FAKE_VERSION"
check "... not for another version" not_program "$TMP/program" 9.9.9
printf 'MZ not an ELF %s\n' "$FAKE_VERSION" > "$TMP/program.exe"
check "a Windows program is not one" not_program "$TMP/program.exe" "$FAKE_VERSION"
printf '\177ELF\002\001\001\000\000\000\000\000\000\000\000\000\002\000\267\000 %s\n' "$FAKE_VERSION" > "$TMP/program.arm"
check "an arm64 ELF is not one" not_program "$TMP/program.arm" "$FAKE_VERSION"
check "a file that is not there is not one" not_program "$TMP/no-program" "$FAKE_VERSION"

# ─── Prepare ────────────────────────────────────────────────────────────────

echo "--- prepare"
ROOT_A="$(new_root prepare)"
new_github prepare
gh_seed_app "$FAKE_VERSION"
run_office "$ROOT_A"
FOLDER="$ROOT_A/dist/office-server-$FAKE_VERSION"
check "a prepare run succeeds" test "$STATUS" -eq 0
check "... building once" test "$BUILD_CALLS" -eq 1
check "the folder holds exactly the four files" \
  test "$(cd "$FOLDER" && ls -A | LC_ALL=C sort)" = "$(office_release_files "$FAKE_VERSION")"
check "the program is the built one" cmp -s "$FOLDER/$PROGRAM_NAME" "$ROOT_A/$OFFICE_RELEASE_BUILT"
check "the .sha256 is its hash and name, as sha256sum -c reads it" \
  test "$(cat "$FOLDER/$PROGRAM_NAME.sha256")" = "$(office_release_sha256 "$FOLDER/$PROGRAM_NAME")  $PROGRAM_NAME"
check "the installer installs the version" grep -qx "OFFICE_VERSION=\"$FAKE_VERSION\"" "$FOLDER/$OFFICE_RELEASE_INSTALLER"
SOURCE_NAME="ai-bridge-office-server-$FAKE_VERSION-source.txt"
ROOT_A_HEAD="$(git -C "$ROOT_A" rev-parse HEAD)"
check "the source file links to the commit it was built from" \
  grep -qx "    https://github.com/Birkankader/ai-bridge-desktop/tree/$ROOT_A_HEAD" "$FOLDER/$SOURCE_NAME"
check "... and to its download" grep -qx "    https://github.com/Birkankader/ai-bridge-desktop/archive/$ROOT_A_HEAD.zip" "$FOLDER/$SOURCE_NAME"
check "... names the licence" grep -q "GNU Affero General Public License, version 3" "$FOLDER/$SOURCE_NAME"
check "... and is read back as that commit" test "$(release_desktop_source_commit "$FOLDER/$SOURCE_NAME" "$FAKE_VERSION" office_release_source_text)" = "$ROOT_A_HEAD"
check "no source is packed" test -z "$(find "$ROOT_A/dist" -name '*.zip')"
check "it says where the source is" contains "$OUT" "/tree/$ROOT_A_HEAD"
check "nothing was uploaded" test "$(grep -c '^gh release' "$GH_STORE/log")" -eq 0
check "it says how to publish" contains "$OUT" "office-server-release --publish"
check "an app release of the same version is no obstacle" not_contains "$OUT" "already has"

run_office "$ROOT_A"
check "a second prepare run makes the folder anew" test "$STATUS" -eq 0
check "... with the same four files" \
  test "$(cd "$FOLDER" && ls -A | LC_ALL=C sort)" = "$(office_release_files "$FAKE_VERSION")"

echo "--- prepare refuses before the build"
expect_prepare_refused() { # <description> <text>
  check "$1: refused" test "$STATUS" -ne 0
  check "... saying '$2'" contains "$OUT" "$2"
  check "... before the build" test "$BUILD_CALLS" -eq 0
}
ROOT_B="$(new_root untracked)"
new_github untracked
echo "stray" > "$ROOT_B/stray.txt"
run_office "$ROOT_B"
expect_prepare_refused "an untracked file" "changes that are not committed"
check "... naming it" contains "$OUT" "stray.txt"

ROOT_B="$(new_root changed)"
new_github changed
echo "# changed" >> "$ROOT_B/$OFFICE_RELEASE_INSTALLER_SOURCE"
run_office "$ROOT_B"
expect_prepare_refused "a changed file" "changes that are not committed"

ROOT_B="$(new_root not-pushed)"
for GH_SOURCE_STATUS in missing ahead diverged; do
  new_github "not-pushed-$GH_SOURCE_STATUS"
  run_office "$ROOT_B"
  expect_prepare_refused "a commit that is not on the public main ($GH_SOURCE_STATUS)" "Push it there first"
done
GH_SOURCE_STATUS="identical"

ROOT_B="$(new_root private-source)"
new_github private-source
GH_SOURCE_PRIVATE=1
run_office "$ROOT_B"
GH_SOURCE_PRIVATE=""
expect_prepare_refused "a source that needs an account" "does not open without an account"

ROOT_B="$(new_root older-commit)"
new_github older-commit
GH_SOURCE_STATUS="behind"
run_office "$ROOT_B"
GH_SOURCE_STATUS="identical"
check "an older commit of main is public too" test "$STATUS" -eq 0

ROOT_B="$(new_root exists)"
new_github exists
gh_seed "$TAG" false true
run_office "$ROOT_B"
expect_prepare_refused "a release of the version that exists" "already has a release $TAG (a published beta)"

ROOT_B="$(new_root exists-draft)"
new_github exists-draft
gh_seed "$TAG" true true
run_office "$ROOT_B"
expect_prepare_refused "a draft of the version" "publish again (bash ./scripts/build.sh office-server-release --publish)"

ROOT_B="$(new_root newer)"
new_github newer
gh_seed "office-server-v0.90.0" false true
run_office "$ROOT_B"
expect_prepare_refused "a newer office server" "has a newer office server, office-server-v0.90.0"

ROOT_B="$(new_root newer-app)"
new_github newer-app
gh_seed_app "0.95.0"
run_office "$ROOT_B"
check "a newer app release is no obstacle" test "$STATUS" -eq 0

echo "--- prepare refuses what the build left"
ROOT_B="$(new_root no-program)"
new_github no-program
FAKE_BUILT=0 run_office "$ROOT_B"
check "a build that left no program is refused" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "office-server-build left no program"
ROOT_B="$(new_root other-version)"
new_github other-version
FAKE_BUILT_VERSION=0.79.0 run_office "$ROOT_B"
check "a program of another version is refused" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "is not an x86-64 Linux program of version $FAKE_VERSION"
ROOT_B="$(new_root moved)"
new_github moved
FAKE_BUILD_COMMITS=1 run_office "$ROOT_B"
check "a checkout that moved during the build is refused" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "while the program was built"
check "... and does not call the release prepared" not_contains "$OUT" "Prepared the office server"

# ─── Publish ────────────────────────────────────────────────────────────────

prepared() { # prepared <name>: a prepared repository, an app release marked Latest, P_ROOT and P_FOLDER
  P_ROOT="$(new_root "$1")"
  new_github "$1"
  gh_seed_app "0.80.0"
  run_office "$P_ROOT"
  [[ "$STATUS" == 0 ]] || fail "prepare for $1: $OUT"
  P_FOLDER="$P_ROOT/dist/office-server-$FAKE_VERSION"
  APP_LATEST="$(cat "$GH_STORE/latest")"
}

echo "--- publish"
prepared publish
HEAD_BEFORE="$(gh_head)"
run_office "$P_ROOT" --publish
RELEASE="$(gh_folder "$TAG")"
INSTALLER_RELEASE="$(gh_folder "$OFFICE_RELEASE_INSTALLER_TAG")"
check "a publish run succeeds" test "$STATUS" -eq 0
check "... without building" test "$BUILD_CALLS" -eq 0
check "release $TAG exists" test -n "$RELEASE"
check "... published" test "$(cat "$RELEASE/draft")" = false
check "... as a prerelease" test "$(cat "$RELEASE/prerelease")" = true
check "... made as a draft prerelease first" grep -q "^gh release create $TAG --repo $RELEASE_DESKTOP_REPO --draft --prerelease " "$GH_STORE/log"
check "... and published without becoming Latest" grep -q "^gh release edit $TAG --repo $RELEASE_DESKTOP_REPO --draft=false --latest=false$" "$GH_STORE/log"
check "... holding exactly the four files" \
  test "$(ls -A "$RELEASE/assets" | LC_ALL=C sort)" = "$(office_release_files "$FAKE_VERSION")"
check "... the program byte for byte" cmp -s "$RELEASE/assets/$PROGRAM_NAME" "$P_FOLDER/$PROGRAM_NAME"
check "... titled with the version" test "$(cat "$RELEASE/title")" = "AI Bridge office server $FAKE_VERSION"
check "... with the install command in its notes" grep -qF "curl -fsSL $OFFICE_RELEASE_INSTALLER_URL | bash" "$RELEASE/notes"
check "... and the link to its source" grep -qF "$RELEASE_DESKTOP_SOURCE_URL/tree/$(git -C "$P_ROOT" rev-parse HEAD)" "$RELEASE/notes"
check "the app's release is still Latest" test "$(cat "$GH_STORE/latest")" = "$APP_LATEST"
check "release $OFFICE_RELEASE_INSTALLER_TAG exists" test -n "$INSTALLER_RELEASE"
check "... a published prerelease" test "$(cat "$INSTALLER_RELEASE/draft") $(cat "$INSTALLER_RELEASE/prerelease")" = "false true"
check "... made not Latest" grep -q "^gh release create $OFFICE_RELEASE_INSTALLER_TAG --repo $RELEASE_DESKTOP_REPO --prerelease --latest=false " "$GH_STORE/log"
check "... holding only the installer" test "$(ls -A "$INSTALLER_RELEASE/assets")" = "$OFFICE_RELEASE_INSTALLER"
check "... the one of this version" cmp -s "$INSTALLER_RELEASE/assets/$OFFICE_RELEASE_INSTALLER" "$P_FOLDER/$OFFICE_RELEASE_INSTALLER"
check "the install command's address was read back" grep -qF "fetch $OFFICE_RELEASE_INSTALLER_URL" "$GH_STORE/log"
check "it says it is live, with the install command" contains "$OUT" "curl -fsSL $OFFICE_RELEASE_INSTALLER_URL | bash"
check "the tag of $TAG is on a commit of its own, which GitHub dates the release by" test "$(cat "$RELEASE/target")" != "$HEAD_BEFORE"
check "... the head of main, moved forward to it" test "$(cat "$RELEASE/target")" = "$(gh_head)"
check "... made on the old head for this tag, changing no file" \
  grep -qx "$(cat "$RELEASE/target") $HEAD_BEFORE Release $TAG" "$GH_STORE/commits"
check "... the draft naming it" grep -q "^gh release create $TAG --repo $RELEASE_DESKTOP_REPO --draft --prerelease --target $(cat "$RELEASE/target") " "$GH_STORE/log"
check "the installer's release is on the same commit, so the two are listed together" \
  test "$(cat "$INSTALLER_RELEASE/target")" = "$(cat "$RELEASE/target")"
check "... made there" grep -q "^gh release create $OFFICE_RELEASE_INSTALLER_TAG .* --target $(cat "$RELEASE/target") " "$GH_STORE/log"
check "... and only one commit was made" test "$(wc -l < "$GH_STORE/commits")" -eq 1

STATE_BEFORE="$(cd "$GH_STORE" && find . -type f -not -name log | LC_ALL=C sort | xargs cksum)"
run_office "$P_ROOT" --publish
check "publishing again succeeds" test "$STATUS" -eq 0
check "... taking the release up as it is" contains "$OUT" "was published already, with exactly these files"
check "... making nothing new" test "$(gh_calls create)" -eq 2
check "... and no second commit" test "$(wc -l < "$GH_STORE/commits")" -eq 1
check "... and GitHub holds what it held" \
  test "$(cd "$GH_STORE" && find . -type f -not -name log | LC_ALL=C sort | xargs cksum)" = "$STATE_BEFORE"

echo "--- the next version replaces the installer"
FAKE_VERSION="0.82.0"
run_office "$P_ROOT"
check "the next version prepares" test "$STATUS" -eq 0
run_office "$P_ROOT" --publish
check "... and publishes" test "$STATUS" -eq 0
check "... uploading over the installer" grep -q "^gh release upload $OFFICE_RELEASE_INSTALLER_TAG .*$OFFICE_RELEASE_INSTALLER --repo $RELEASE_DESKTOP_REPO --clobber$" "$GH_STORE/log"
check "... which now installs it" grep -qx 'OFFICE_VERSION="0.82.0"' "$(gh_folder "$OFFICE_RELEASE_INSTALLER_TAG")/assets/$OFFICE_RELEASE_INSTALLER"
check "... and there is still one installer release" test "$(grep -c "^$OFFICE_RELEASE_INSTALLER_TAG\$" <(cat "$GH_STORE"/r*/tag))" -eq 1
check "the older version's release stays" test -n "$(gh_folder "office-server-v0.81.0")"
check "the new version is on a commit of its own, after the older one's" \
  grep -qx "$(cat "$(gh_folder office-server-v0.82.0)/target") $(cat "$(gh_folder office-server-v0.81.0)/target") Release office-server-v0.82.0" "$GH_STORE/commits"
check "... and the installer's release moved to it" \
  test "$(cat "$(gh_folder "$OFFICE_RELEASE_INSTALLER_TAG")/target")" = "$(cat "$(gh_folder office-server-v0.82.0)/target")"
check "... by moving its tag" grep -q "^gh api -X PATCH repos/$RELEASE_DESKTOP_REPO/git/refs/tags/$OFFICE_RELEASE_INSTALLER_TAG -f sha=$(cat "$(gh_folder office-server-v0.82.0)/target") -F force=true --silent$" "$GH_STORE/log"
FAKE_VERSION="0.81.0"
run_office "$P_ROOT" --publish
check "publishing the older version again is refused" test "$STATUS" -ne 0
check "... the installer is never moved back" contains "$OUT" "has a newer office server, office-server-v0.82.0"

echo "--- publish refuses a folder that is not what was prepared"
expect_publish_refused() { # <description> <text>
  check "$1: refused" test "$STATUS" -ne 0
  check "... saying '$2'" contains "$OUT" "$2"
  check "... uploading nothing" test "$(grep -c '^gh release \(create\|upload\|edit\)' "$GH_STORE/log")" -eq 0
  check "... and making no commit" test "$(grep -c '^gh api -X' "$GH_STORE/log")" -eq 0
}
P_ROOT="$(new_root nothing)"
new_github nothing
run_office "$P_ROOT" --publish
expect_publish_refused "nothing prepared" "Nothing is prepared for $FAKE_VERSION"

prepared extra
echo "notes" > "$P_FOLDER/notes.txt"
: > "$GH_STORE/log"
run_office "$P_ROOT" --publish
expect_publish_refused "an extra file in the folder" "must hold exactly these files"

prepared changed-program
printf 'patched\n' >> "$P_FOLDER/$PROGRAM_NAME"
: > "$GH_STORE/log"
run_office "$P_ROOT" --publish
expect_publish_refused "a program changed after the prepare run" "is not the hash and name of $PROGRAM_NAME"

prepared changed-installer
sed -i "s/^OFFICE_VERSION=\"$FAKE_VERSION\"\$/OFFICE_VERSION=\"0.70.0\"/" "$P_FOLDER/$OFFICE_RELEASE_INSTALLER"
: > "$GH_STORE/log"
run_office "$P_ROOT" --publish
expect_publish_refused "an installer that names another version" "must name version $FAKE_VERSION in its one OFFICE_VERSION line"

prepared crlf-installer
sed -i 's/$/\r/' "$P_FOLDER/$OFFICE_RELEASE_INSTALLER"
: > "$GH_STORE/log"
run_office "$P_ROOT" --publish
expect_publish_refused "an installer with CRLF line endings" "CRLF line endings"

prepared changed-source
sed -i 's|/tree/[0-9a-f]*|/tree/0000000000000000000000000000000000000000|' "$P_FOLDER/$SOURCE_NAME"
: > "$GH_STORE/log"
run_office "$P_ROOT" --publish
expect_publish_refused "a source file changed after the prepare run" "is not the link to the source"

prepared source-gone
: > "$GH_STORE/log"
GH_SOURCE_STATUS="missing"
run_office "$P_ROOT" --publish
GH_SOURCE_STATUS="identical"
expect_publish_refused "a source commit that is not public any more" "Push it there first"

prepared not-prerelease
gh_seed "$TAG" false false
: > "$GH_STORE/log"
run_office "$P_ROOT" --publish
expect_publish_refused "a release of the version that is not a prerelease" "an office server is always a prerelease"

echo "--- publish leaves nothing half done"
prepared tamper
GH_TAMPER="$PROGRAM_NAME"
run_office "$P_ROOT" --publish
GH_TAMPER=""
check "a release that does not hold the files built here fails" test "$STATUS" -ne 0
check "... saying which file differs" contains "$OUT" "$PROGRAM_NAME"
check "... and the draft it made is deleted" test -z "$(gh_folder "$TAG")"
check "... with no installer release made" test -z "$(gh_folder "$OFFICE_RELEASE_INSTALLER_TAG")"

prepared installer-release-draft
gh_seed "$OFFICE_RELEASE_INSTALLER_TAG" true true
run_office "$P_ROOT" --publish
check "an installer release that is a draft: the version is published, the installer is not moved" test "$STATUS" -ne 0
check "... saying what is wrong with it" contains "$OUT" "must be one published prerelease, and it is a draft of a beta"
check "... and that the version is published" test "$(cat "$(gh_folder "$TAG")/draft")" = false

prepared upload-fails
gh_seed "$OFFICE_RELEASE_INSTALLER_TAG" false true
GH_FAIL_ON=upload
run_office "$P_ROOT" --publish
GH_FAIL_ON=""
check "an installer that cannot be replaced fails" test "$STATUS" -ne 0
check "... saying to publish again" contains "$OUT" "could not replace the installer. $TAG is published; publish again to finish"
run_office "$P_ROOT" --publish
check "... and publishing again finishes it" test "$STATUS" -eq 0
check "... with the installer moved" cmp -s "$(gh_folder "$OFFICE_RELEASE_INSTALLER_TAG")/assets/$OFFICE_RELEASE_INSTALLER" "$P_FOLDER/$OFFICE_RELEASE_INSTALLER"

prepared commit-fails
GH_FAIL_ON=commit
run_office "$P_ROOT" --publish
GH_FAIL_ON=""
check "a commit for the tag that cannot be made fails" test "$STATUS" -ne 0
check "... saying nothing was uploaded" contains "$OUT" "could not make the commit for $TAG in $RELEASE_DESKTOP_REPO. Nothing was uploaded."
check "... with no release made" test -z "$(gh_folder "$TAG")$(gh_folder "$OFFICE_RELEASE_INSTALLER_TAG")"
check "... and main where it was" test "$(gh_head)" = "$GH_FIRST_COMMIT"

prepared branch-fails
GH_FAIL_ON=branch
run_office "$P_ROOT" --publish
GH_FAIL_ON=""
check "a main that cannot be moved to the commit fails" test "$STATUS" -ne 0
check "... saying so" contains "$OUT" "could not move main of $RELEASE_DESKTOP_REPO to the commit for $TAG"
check "... with no release made" test -z "$(gh_folder "$TAG")"

prepared move-fails
gh_seed "$OFFICE_RELEASE_INSTALLER_TAG" false true
GH_FAIL_ON=move
run_office "$P_ROOT" --publish
GH_FAIL_ON=""
check "an installer's tag that cannot be moved: the publish still succeeds" test "$STATUS" -eq 0
check "... with the installer replaced" cmp -s "$(gh_folder "$OFFICE_RELEASE_INSTALLER_TAG")/assets/$OFFICE_RELEASE_INSTALLER" "$P_FOLDER/$OFFICE_RELEASE_INSTALLER"
check "... and a note saying how to move it" contains "$OUT" "keeps its place in GitHub's list: gh could not move its tag"

prepared ref-fails
gh_seed "$OFFICE_RELEASE_INSTALLER_TAG" false true
GH_FAIL_ON=ref
run_office "$P_ROOT" --publish
GH_FAIL_ON=""
check "a version's commit that cannot be read: the publish still succeeds" test "$STATUS" -eq 0
check "... with the installer replaced" cmp -s "$(gh_folder "$OFFICE_RELEASE_INSTALLER_TAG")/assets/$OFFICE_RELEASE_INSTALLER" "$P_FOLDER/$OFFICE_RELEASE_INSTALLER"
check "... its tag left alone" bash -c '! grep -q "git/refs/tags/" "$0"' "$GH_STORE/log"
check "... and a note" contains "$OUT" "could not read the commit of $TAG"

echo "--- the app's update feed"
prepared feed
GH_LATEST_ANYWAY=1
run_office "$P_ROOT" --publish
GH_LATEST_ANYWAY=""
check "a publish after which the app's feed no longer answers fails" test "$STATUS" -ne 0
check "... loudly" contains "$OUT" "THE APP'S UPDATE FEED NO LONGER ANSWERS"
check "... saying how to put it right" contains "$OUT" "--latest"

P_ROOT="$(new_root no-app)"
new_github no-app
run_office "$P_ROOT"
run_office "$P_ROOT" --publish
check "with no app release at all (no feed before), a publish succeeds" test "$STATUS" -eq 0

echo "--- build.sh"
OUT="$(bash "$REPO/scripts/build.sh" office-server-release --beta 2>&1)"
STATUS=$?
check "office-server-release with an unknown option is refused by build.sh" test "$STATUS" -ne 0
check "... with the usage" contains "$OUT" "office-server-release --publish"

echo
if [[ "$FAILURES" -ne 0 ]]; then
  echo "office-server-release.test.sh: $FAILURES failed, $PASSED passed" >&2
  exit 1
fi
echo "office-server-release.test.sh: $PASSED passed"
