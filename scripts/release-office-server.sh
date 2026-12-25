#!/usr/bin/env bash
# release-office-server.sh - `office-server-release`: publish the office server, so that whoever runs one
# installs and updates it with one command and without root (docs/desktop/OFFICE.md, "Installing the
# server"). Sourced by scripts/build.sh after release-desktop.sh, whose GitHub helpers it uses
# (release_desktop_gh, release_desktop_fetch, the releases listing, release_desktop_verify_release and
# release_desktop_drop_own_draft), and by scripts/test/office-server-release.test.sh; never run on its own.
#
# What goes where, in the releases repository of the app (RELEASE_DESKTOP_REPO, public):
#
#   office-server-v<ver>   one prerelease a version: ai-bridge-office-server-<ver>-linux-x64 (the static
#                          program), its .sha256, ai-bridge-office-server-<ver>-source.txt (where its
#                          AGPL corresponding source is: the commit it was built from, in the public
#                          repository OFFICE_RELEASE_SOURCE_REPO) and install-office-server.sh, which
#                          installs <ver>.
#   office-server          a prerelease that holds only install-office-server.sh, the newest one: the
#                          address the install command names. Every publish replaces it.
#
# Both are prereleases on purpose, and never Latest: GitHub makes a new release that is not a prerelease
# Latest, and the app's update feed is the latest.json of the release marked Latest
# (.../releases/latest/download/latest.json). An office release marked Latest would stop every installed
# app from finding its updates. The publish run reads that feed before and after, and says so loudly if
# it stopped answering.
#
# Two runs, with the user's review between them, as release-desktop:
#
#   office-server-release            PREPARE: the program (office-server-build, in Docker), its .sha256,
#                                    the installer with the version written in, and the link to the source, into
#                                    dist/office-server-<ver>/. Nothing is uploaded.
#   office-server-release --publish  PUBLISH exactly what that folder holds: release office-server-v<ver>
#                                    as a draft, every file read back and compared, then published, then
#                                    the installer of release office-server replaced, then both read back
#                                    from the public addresses.
#
# The version is the app's, [workspace.package] version in desktop/Cargo.toml: the office server is a
# crate of that workspace. A version is published once, so a new office server needs a new version.

OFFICE_RELEASE_TAG_PREFIX="office-server-v"
OFFICE_RELEASE_INSTALLER_TAG="office-server"
OFFICE_RELEASE_INSTALLER="install-office-server.sh"
OFFICE_RELEASE_INSTALLER_SOURCE="scripts/office-server/install.sh"
OFFICE_RELEASE_INSTALLER_URL="$RELEASE_DESKTOP_BASE_URL/download/$OFFICE_RELEASE_INSTALLER_TAG/$OFFICE_RELEASE_INSTALLER"
# The public repository the source link names, and the branch its commits are on.
OFFICE_RELEASE_SOURCE_REPO="Birkankader/ai-bridge-desktop"
OFFICE_RELEASE_SOURCE_BRANCH="main"
OFFICE_RELEASE_SOURCE_URL="https://github.com/$OFFICE_RELEASE_SOURCE_REPO"
# Where office-server-build leaves the program.
OFFICE_RELEASE_BUILT="desktop/target/office-server-linux/ai-bridge-office-server"

office_release_usage() {
  echo "Usage: bash ./scripts/build.sh office-server-release             (prepare: build into dist/office-server-<ver>/)" >&2
  echo "       bash ./scripts/build.sh office-server-release --publish   (publish what was prepared, on GitHub)" >&2
}

office_release_dir() { echo "$1/dist/office-server-$2"; }
office_release_program() { echo "ai-bridge-office-server-$1-linux-x64"; }
office_release_source() { echo "ai-bridge-office-server-$1-source.txt"; }
office_release_asset_url() { echo "$RELEASE_DESKTOP_BASE_URL/download/$OFFICE_RELEASE_TAG_PREFIX$1/$2"; }

# The names of the files a prepared folder holds, sorted, one a line.
office_release_files() {
  local program
  program="$(office_release_program "$1")"
  printf '%s\n' "$program" "$program.sha256" "$(office_release_source "$1")" "$OFFICE_RELEASE_INSTALLER" | LC_ALL=C sort
}

# office_release_build <root>: the static Linux program, in <root>/$OFFICE_RELEASE_BUILT.
office_release_build() {
  bash "$1/scripts/build.sh" office-server-build
}

# office_release_source_text <version> <commit>: the file that says where the corresponding source is. A
# link to the exact commit is enough (AGPL section 6d), and it can hold nothing git ignores: the server is
# compiled from tracked files alone, nothing of desktop/organization/ among them.
office_release_source_text() {
  cat <<SOURCE
The AI Bridge office server $1 is free software under the GNU Affero General Public License, version 3.

Its corresponding source is the commit it was built from:

    $OFFICE_RELEASE_SOURCE_URL/tree/$2

The same as a download:

    $OFFICE_RELEASE_SOURCE_URL/archive/$2.zip

The server is in desktop/crates/ai-bridge-office-server; it is built with Docker by:

    bash ./scripts/build.sh office-server-build
SOURCE
}

# office_release_source_commit <file> <version>: the commit <file> links to. Fails when the file is not,
# byte for byte, the one a prepare run writes for that commit and version.
office_release_source_commit() {
  local commit
  commit="$(grep -oE '/tree/[0-9a-f]{40}$' "$1" 2> /dev/null | head -1)"
  commit="${commit#/tree/}"
  if [[ -z "$commit" ]] || ! cmp -s "$1" <(office_release_source_text "$2" "$commit"); then
    echo "${1##*/} is not the link to the source that a prepare run writes for $2." >&2
    return 1
  fi
  echo "$commit"
}

# office_release_head <root>: the commit this checkout is, when it is exactly that commit: no changed and no
# untracked file, or the link would name other source than what is built.
office_release_head() {
  local changed
  changed="$(git -C "$1" status --porcelain)" || return 1
  if [[ -n "$changed" ]]; then
    echo "This repository has changes that are not committed. An office server is published with a link to the commit it was built from, so commit them (or put them away) first:" >&2
    printf '%s\n' "$changed" | head -20 >&2
    return 1
  fi
  git -C "$1" rev-parse HEAD
}

# office_release_check_source_public <commit>: the commit is on the public repository's main branch, so it
# stays there, and its page opens without an account.
office_release_check_source_public() {
  local commit="$1" status page
  # Compared with main: "identical" is its head, "behind" an older commit of it.
  if ! status="$(release_desktop_gh api "repos/$OFFICE_RELEASE_SOURCE_REPO/compare/$OFFICE_RELEASE_SOURCE_BRANCH...$commit" --jq .status)" \
    || [[ "${status//$'\r'/}" != identical && "${status//$'\r'/}" != behind ]]; then
    echo "Commit $commit is not on the $OFFICE_RELEASE_SOURCE_BRANCH branch of $OFFICE_RELEASE_SOURCE_REPO, and the release links to it as the source. Push it there first." >&2
    return 1
  fi
  page="$(mktemp)" || return 1
  if ! release_desktop_fetch "$OFFICE_RELEASE_SOURCE_URL/tree/$commit" "$page" 2> /dev/null; then
    rm -f "$page"
    echo "$OFFICE_RELEASE_SOURCE_URL/tree/$commit does not open without an account, and it is the source the release links to. $OFFICE_RELEASE_SOURCE_REPO must be public." >&2
    return 1
  fi
  rm -f "$page"
}

office_release_sha256() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  else
    shasum -a 256 "$1" | awk '{ print $1 }'
  fi
}

# office_release_is_program <file> <version>: a 64-bit little-endian x86-64 ELF program (what the installer
# can run) that carries the version text (`--version` prints it from the program's own bytes).
office_release_is_program() {
  local head
  [[ -f "$1" ]] || return 1
  head="$(od -An -tx1 -N20 "$1" | tr -d ' \n')"
  [[ "${head:0:12}" == "7f454c460201" && "${head:36:4}" == "3e00" ]] || return 1
  LC_ALL=C grep -aqF "$2" "$1"
}

# office_release_write_installer <root> <version> <out>: the installer of the repository with the version
# written into its one empty OFFICE_VERSION line, checked to be bash that parses.
office_release_write_installer() {
  local source="$1/$OFFICE_RELEASE_INSTALLER_SOURCE" version="$2" out="$3" count
  if [[ ! -f "$source" ]]; then
    echo "$OFFICE_RELEASE_INSTALLER_SOURCE does not exist." >&2
    return 1
  fi
  count="$(grep -c '^OFFICE_VERSION=""$' "$source" || true)"
  if [[ "$count" != 1 ]]; then
    echo "$OFFICE_RELEASE_INSTALLER_SOURCE must have exactly one line OFFICE_VERSION=\"\" for the version to go in, and has $count." >&2
    return 1
  fi
  # -b: the file's own line endings (LF), whatever sed does with text on Windows.
  sed -b "s/^OFFICE_VERSION=\"\"\$/OFFICE_VERSION=\"$version\"/" "$source" > "$out"
  office_release_check_installer "$out" "$version"
}

# office_release_check_installer <file> <version>: one OFFICE_VERSION line, naming <version>, no carriage
# return (the bash of a Linux server refuses one) and bash that parses.
office_release_check_installer() {
  local file="$1" version="$2" lines
  if [[ "$(tr -cd '\r' < "$file" | wc -c | tr -d ' ')" != 0 ]]; then
    echo "${file##*/} has CRLF line endings, which the bash of a Linux server refuses." >&2
    return 1
  fi
  lines="$(grep -c '^OFFICE_VERSION=' "$file" || true)"
  if [[ "$lines" != 1 ]] || ! grep -qx "OFFICE_VERSION=\"$version\"" "$file"; then
    echo "${file##*/} must name version $version in its one OFFICE_VERSION line, and does not ($(grep '^OFFICE_VERSION=' "$file" | head -3 | tr '\n' ' '))." >&2
    return 1
  fi
  if ! bash -n "$file"; then
    echo "${file##*/} is not bash that parses." >&2
    return 1
  fi
}

# office_release_newest: the highest version among the published office-server-v<version> releases.
office_release_newest() {
  local name draft prerelease
  while IFS=$'\t' read -r name draft prerelease; do
    if [[ "$name" == "$OFFICE_RELEASE_TAG_PREFIX"* && "$draft" == false ]]; then
      printf '%s\n' "${name#"$OFFICE_RELEASE_TAG_PREFIX"}"
    fi
  done <<< "$RELEASES_LISTING" | sort -V | tail -1
}

# office_release_check_not_older <version>: no published office server is newer: the installer must never
# move back.
office_release_check_not_older() {
  local version="$1" newest
  newest="$(office_release_newest)"
  if [[ -n "$newest" && "$newest" != "$version" && "$(printf '%s\n' "$newest" "$version" | sort -V | tail -1)" == "$newest" ]]; then
    echo "$RELEASE_DESKTOP_REPO has a newer office server, $OFFICE_RELEASE_TAG_PREFIX$newest, than $version; the installer is never moved back. Raise the version in desktop/Cargo.toml (desktop-version)." >&2
    return 1
  fi
}

# office_release <root> <version> [--publish]
office_release() {
  local root="$1" version="$2" publish=0
  shift 2
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --publish) publish=1 ;;
      *) echo "Unknown option: $1" >&2; office_release_usage; return 1 ;;
    esac
    shift
  done
  if [[ "$publish" == 1 ]]; then
    office_release_publish "$root" "$version"
  else
    office_release_prepare "$root" "$version"
  fi
}

# office_release_prepare <root> <version>, in this order; every check that can refuse comes before the
# build, and nothing is uploaded:
#   1. this checkout is exactly one commit (office_release_head), which the release links to as its source;
#   2. the releases repository can be published to, has no release office-server-v<ver> yet and no newer
#      office server, and the commit is public (office_release_check_source_public);
#   3. office-server-build, the program it leaves is an x86-64 ELF of this version, and the checkout is
#      still that commit;
#   4. the program, its .sha256, the installer that installs <ver> and the link to the source, in
#      dist/office-server-<ver>/, which is made anew.
office_release_prepare() {
  local root="$1" version="$2" folder program built hash commit after
  folder="$(office_release_dir "$root" "$version")"
  program="$(office_release_program "$version")"
  built="$root/$OFFICE_RELEASE_BUILT"

  commit="$(office_release_head "$root")" || return 1

  release_desktop_check_repository || return 1
  release_desktop_list_releases || return 1
  release_desktop_find "$OFFICE_RELEASE_TAG_PREFIX$version"
  if [[ "$FOUND_COUNT" -gt 0 ]]; then
    echo "$RELEASE_DESKTOP_REPO already has a release $OFFICE_RELEASE_TAG_PREFIX$version ($FOUND_STATE). A version is published once: raise the version in desktop/Cargo.toml (desktop-version) instead." >&2
    if [[ "$FOUND_DRAFT" == true ]]; then
      echo "If it is the draft of a publish run that stopped, publish again (bash ./scripts/build.sh office-server-release --publish), or delete the draft yourself: gh release delete $OFFICE_RELEASE_TAG_PREFIX$version --repo $RELEASE_DESKTOP_REPO --yes" >&2
    fi
    return 1
  fi
  office_release_check_not_older "$version" || return 1
  office_release_check_source_public "$commit" || return 1

  rm -rf "$folder"
  mkdir -p "$folder"
  # A program an earlier build left must not be taken for this one's.
  rm -f "$built"
  office_release_build "$root" || return 1
  if [[ ! -f "$built" ]]; then
    echo "office-server-build left no program at $OFFICE_RELEASE_BUILT." >&2
    return 1
  fi
  if ! office_release_is_program "$built" "$version"; then
    echo "$OFFICE_RELEASE_BUILT is not an x86-64 Linux program of version $version." >&2
    return 1
  fi
  after="$(office_release_head "$root")" || return 1
  if [[ "$after" != "$commit" ]]; then
    echo "This checkout moved from $commit to $after while the program was built, so it is not known which of them it is. Prepare the office server again." >&2
    return 1
  fi
  cp "$built" "$folder/$program"
  hash="$(office_release_sha256 "$folder/$program")"
  printf '%s  %s\n' "$hash" "$program" > "$folder/$program.sha256"
  office_release_write_installer "$root" "$version" "$folder/$OFFICE_RELEASE_INSTALLER" || return 1
  office_release_source_text "$version" "$commit" > "$folder/$(office_release_source "$version")"

  echo "Prepared the office server $version in ${folder#"$root"/}/:"
  office_release_files "$version" | sed 's/^/  /'
  echo "Its source: $OFFICE_RELEASE_SOURCE_URL/tree/$commit"
  echo "Nothing was uploaded. Review the files, then publish exactly these (no build) with:"
  echo "  bash ./scripts/build.sh office-server-release --publish"
  echo "Keep the folder as it is until then: the publish run checks these files and uploads them."
}

# office_release_check_prepared <root> <version>: the folder holds exactly what the prepare run left: the
# four files and nothing else, a program of this version, a .sha256 that is its hash and name, an
# installer that installs this version.
office_release_check_prepared() {
  local root="$1" version="$2" folder program have want line
  folder="$(office_release_dir "$root" "$version")"
  program="$(office_release_program "$version")"
  if [[ ! -d "$folder" ]]; then
    echo "Nothing is prepared for $version: ${folder#"$root"/}/ does not exist." >&2
    echo "Run the prepare step first: bash ./scripts/build.sh office-server-release" >&2
    return 1
  fi
  have="$(cd "$folder" && find . -mindepth 1 -maxdepth 1 | sed 's|^\./||' | LC_ALL=C sort)"
  want="$(office_release_files "$version")"
  if [[ "$have" != "$want" ]]; then
    echo "${folder#"$root"/}/ must hold exactly these files:" >&2
    while IFS= read -r line; do echo "  $line" >&2; done <<< "$want"
    echo "and holds:" >&2
    while IFS= read -r line; do echo "  ${line:-(nothing)}" >&2; done <<< "$have"
    echo "Prepare the office server again." >&2
    return 1
  fi
  if ! office_release_is_program "$folder/$program" "$version"; then
    echo "$program is not an x86-64 Linux program of version $version. Prepare the office server again." >&2
    return 1
  fi
  if [[ "$(cat "$folder/$program.sha256")" != "$(office_release_sha256 "$folder/$program")  $program" ]]; then
    echo "$program.sha256 is not the hash and name of $program: one of them changed after the prepare run. Prepare the office server again." >&2
    return 1
  fi
  office_release_check_installer "$folder/$OFFICE_RELEASE_INSTALLER" "$version" || {
    echo "Prepare the office server again." >&2
    return 1
  }
  office_release_source_commit "$folder/$(office_release_source "$version")" "$version" > /dev/null || {
    echo "Prepare the office server again." >&2
    return 1
  }
}

# office_release_publish <root> <version>. In this order, and the first thing wrong refuses it:
#   1. the folder holds what the prepare run left (office_release_check_prepared);
#   2. the releases repository can be published to, no office server there is newer, a release
#      office-server-v<ver> that exists already is one prerelease, and the commit the source file links
#      to is public;
#   3. release office-server-v<ver> is made, a draft prerelease that only the owner sees, with the four
#      files, its tag to be put on a commit of its own (release_desktop_dated_commit, so GitHub lists it
#      by its date and not on the last page); one that exists is taken up as it is;
#   4. it holds exactly these files, byte for byte; a draft this run made and could not verify is
#      deleted, a release that exists is never replaced;
#   5. a draft is published, as a prerelease and not Latest;
#   6. install-office-server.sh of release office-server is replaced (the first publish makes it), and
#      its tag moves to the commit of office-server-v<ver>, so the two are listed together;
#   7. the installer's address and the program's are read back as the installer and a user read them,
#      and the app's update feed must still answer if it did before.
office_release_publish() {
  local root="$1" version="$2" folder tag scratch created=0 feed_before=0 target files=() name commit
  office_release_check_prepared "$root" "$version" || return 1
  folder="$(office_release_dir "$root" "$version")"
  tag="$OFFICE_RELEASE_TAG_PREFIX$version"
  commit="$(office_release_source_commit "$folder/$(office_release_source "$version")" "$version")" || return 1
  while IFS= read -r name; do files+=("$folder/$name"); done < <(office_release_files "$version")

  release_desktop_check_repository || return 1
  release_desktop_list_releases || return 1
  office_release_check_not_older "$version" || return 1
  release_desktop_find "$tag"
  if [[ "$FOUND_COUNT" -gt 1 ]]; then
    echo "$RELEASE_DESKTOP_REPO has $FOUND_COUNT releases tagged $tag (drafts can share a tag). Delete the drafts that are not this release yourself (gh release list --repo $RELEASE_DESKTOP_REPO), then publish again." >&2
    return 1
  fi
  if [[ "$FOUND_COUNT" == 1 && "$FOUND_PRERELEASE" != true ]]; then
    echo "$RELEASE_DESKTOP_REPO already has a release $tag, $FOUND_STATE, and an office server is always a prerelease (one that is not can be Latest, and the app's update feed reads Latest). Put it right on GitHub, then publish again." >&2
    return 1
  fi
  office_release_check_source_public "$commit" || return 1

  if ! scratch="$(mktemp -d)"; then
    echo "This run could not make a temp folder: check TMPDIR. Nothing was uploaded." >&2
    return 1
  fi
  if release_desktop_fetch "$RELEASE_DESKTOP_FEED_URL" "$scratch/feed-before" 2> /dev/null; then
    feed_before=1
  fi
  echo "Publishing $tag to $RELEASE_DESKTOP_REPO, exactly as it was prepared:"
  printf '  %s\n' "${files[@]##*/}"

  # 3. The draft.
  if [[ "$FOUND_COUNT" == 0 ]]; then
    created=1
    office_release_notes "$version" "$commit" > "$scratch/notes.md"
    if ! target="$(release_desktop_dated_commit "$tag")"; then
      rm -rf "$scratch"
      return 1
    fi
    if ! release_desktop_gh release create "$tag" --repo "$RELEASE_DESKTOP_REPO" --draft --prerelease --target "$target" \
      --title "AI Bridge office server $version" --notes-file "$scratch/notes.md" "${files[@]}"; then
      echo "gh could not make release $tag a draft with its files." >&2
      release_desktop_drop_own_draft "$tag"
      rm -rf "$scratch"
      return 1
    fi
    FOUND_DRAFT=true
  else
    echo "Release $tag exists already ($FOUND_STATE): it is taken up if it holds exactly these files."
  fi

  # 4. What it holds.
  if ! release_desktop_verify_release "$tag" "$scratch" "${files[@]}"; then
    if [[ "$created" == 1 ]]; then
      release_desktop_drop_own_draft "$tag"
    else
      echo "Nothing was changed: a release that exists is never replaced. If it is a draft a publish run left, delete it yourself (gh release delete $tag --repo $RELEASE_DESKTOP_REPO --yes), then publish again." >&2
    fi
    rm -rf "$scratch"
    return 1
  fi

  # 5. Publish, as a prerelease that is never Latest.
  if [[ "$FOUND_DRAFT" == true ]]; then
    if ! release_desktop_gh release edit "$tag" --repo "$RELEASE_DESKTOP_REPO" --draft=false --latest=false; then
      echo "gh could not publish the draft $tag. It holds exactly these files, checked; publish again to finish." >&2
      rm -rf "$scratch"
      return 1
    fi
    echo "Published $tag."
  else
    echo "$tag was published already, with exactly these files, and is left as it is."
  fi

  # 6. The installer the install command names.
  if ! office_release_update_installer "$folder/$OFFICE_RELEASE_INSTALLER" "$version"; then
    rm -rf "$scratch"
    return 1
  fi

  # 7. What users get, and the app's feed.
  if ! office_release_read_back "$folder" "$version" "$scratch" "$feed_before"; then
    rm -rf "$scratch"
    return 1
  fi
  rm -rf "$scratch"
  echo "The office server $version is live. Install or update it, as the user who runs it:"
  echo "  curl -fsSL $OFFICE_RELEASE_INSTALLER_URL | bash"
  echo "  $RELEASE_DESKTOP_BASE_URL/tag/$tag"
}

# office_release_notes <version> <commit>
office_release_notes() {
  local version="$1" commit="$2"
  cat <<NOTES
The AI Bridge office server $version, for x86-64 Linux.

Install it, or update an installed one, as the user who runs it (no root):

    curl -fsSL $OFFICE_RELEASE_INSTALLER_URL | bash

That address always installs the newest office server. This release's own installer installs exactly $version:

    curl -fsSL $(office_release_asset_url "$version" "$OFFICE_RELEASE_INSTALLER") | bash

On a machine that cannot reach GitHub, copy $(office_release_program "$version") and its .sha256 there and run the installer with \`--from <file>\`. \`--help\` lists every option.

Free software under the GNU AGPL v3. The source of this version: $OFFICE_RELEASE_SOURCE_URL/tree/$commit
NOTES
}

# office_release_update_installer <installer> <version>: put the installer into release office-server, a
# published prerelease that holds only it; the first publish makes it. --clobber deletes the old file
# before it uploads the new one, so for a moment the install command finds nothing. Its tag goes on the
# commit of office-server-v<ver>, so GitHub dates it as the version it installs and lists the two
# together; when that cannot be done the installer is still replaced, and a note says so.
office_release_update_installer() {
  local installer="$1" version="$2" tag="$OFFICE_RELEASE_INSTALLER_TAG" commit target=()
  if commit="$(release_desktop_gh api "repos/$RELEASE_DESKTOP_REPO/git/ref/tags/$OFFICE_RELEASE_TAG_PREFIX$version" --jq .object.sha)" \
    && [[ "$commit" =~ ^[0-9a-f]{40,64}$ ]]; then
    target=(--target "$commit")
  else
    commit=""
    echo "Note: gh could not read the commit of $OFFICE_RELEASE_TAG_PREFIX$version, so the release $tag keeps its place in GitHub's list." >&2
  fi
  release_desktop_list_releases || return 1
  release_desktop_find "$tag"
  if [[ "$FOUND_COUNT" == 0 ]]; then
    if release_desktop_gh release create "$tag" --repo "$RELEASE_DESKTOP_REPO" --prerelease --latest=false "${target[@]}" \
      --title "AI Bridge office server installer" \
      --notes "The installer of the AI Bridge office server: curl -fsSL $OFFICE_RELEASE_INSTALLER_URL | bash. Every office server release replaces $OFFICE_RELEASE_INSTALLER here; the program is in the release of its version." \
      "$installer"; then
      return 0
    fi
    echo "gh could not make the release $tag with the installer. $OFFICE_RELEASE_TAG_PREFIX$version is published; publish again to finish." >&2
    return 1
  fi
  if [[ "$FOUND_COUNT" != 1 || "$FOUND_DRAFT" != false || "$FOUND_PRERELEASE" != true ]]; then
    echo "The release tagged $tag in $RELEASE_DESKTOP_REPO must be one published prerelease, and it is $FOUND_STATE (of $FOUND_COUNT). Put it right on GitHub, then publish again: $OFFICE_RELEASE_TAG_PREFIX$version is published, and the installer is not moved yet." >&2
    return 1
  fi
  if ! release_desktop_gh release upload "$tag" "$installer" --repo "$RELEASE_DESKTOP_REPO" --clobber; then
    echo "gh could not replace the installer. $OFFICE_RELEASE_TAG_PREFIX$version is published; publish again to finish." >&2
    return 1
  fi
  if [[ -n "$commit" ]] && ! release_desktop_gh api -X PATCH "repos/$RELEASE_DESKTOP_REPO/git/refs/tags/$tag" \
    -f "sha=$commit" -F force=true --silent; then
    echo "Note: the installer is replaced, but the release $tag keeps its place in GitHub's list: gh could not move its tag to the commit of $OFFICE_RELEASE_TAG_PREFIX$version. To move it yourself: gh api -X PATCH repos/$RELEASE_DESKTOP_REPO/git/refs/tags/$tag -f sha=$commit -F force=true" >&2
  fi
  return 0
}

# office_release_read_back <folder> <version> <scratch> <feed answered before: 1 or 0>: the install command's
# address serves this installer and the program's address this program, byte for byte, asked up to
# RELEASE_DESKTOP_READBACK_TRIES times RELEASE_DESKTOP_READBACK_WAIT seconds apart; and the app's update
# feed answers if it did before the run.
office_release_read_back() {
  local folder="$1" version="$2" scratch="$3" feed_before="$4" try=1 installer_ok=0 program_ok=0 program url
  program="$(office_release_program "$version")"
  url="$(office_release_asset_url "$version" "$program")"
  while true; do
    if [[ "$installer_ok" == 0 ]] && release_desktop_fetch "$OFFICE_RELEASE_INSTALLER_URL" "$scratch/installer" 2> /dev/null \
      && cmp -s "$scratch/installer" "$folder/$OFFICE_RELEASE_INSTALLER"; then
      installer_ok=1
    fi
    if [[ "$program_ok" == 0 ]] && release_desktop_fetch "$url" "$scratch/program" 2> /dev/null \
      && cmp -s "$scratch/program" "$folder/$program"; then
      program_ok=1
    fi
    if [[ "$installer_ok" == 1 && "$program_ok" == 1 ]] || [[ "$try" -ge "$RELEASE_DESKTOP_READBACK_TRIES" ]]; then
      break
    fi
    try=$((try + 1))
    sleep "$RELEASE_DESKTOP_READBACK_WAIT"
  done
  local status=0
  if [[ "$installer_ok" == 0 ]]; then
    echo "The release is published, but $OFFICE_RELEASE_INSTALLER_URL does not serve this $OFFICE_RELEASE_INSTALLER (asked $try times). The install command reads that address." >&2
    status=1
  fi
  if [[ "$program_ok" == 0 ]]; then
    echo "The release is published, but $url does not serve $program (asked $try times). The installer downloads it from there." >&2
    status=1
  fi
  if [[ "$feed_before" == 1 ]] && ! release_desktop_fetch "$RELEASE_DESKTOP_FEED_URL" "$scratch/feed-after" 2> /dev/null; then
    echo "THE APP'S UPDATE FEED NO LONGER ANSWERS: $RELEASE_DESKTOP_FEED_URL answered before this run and does not now." >&2
    echo "Installed apps find no updates until it does. See which release is Latest (gh release list --repo $RELEASE_DESKTOP_REPO) and mark the newest app release v<ver> Latest again: gh release edit v<ver> --repo $RELEASE_DESKTOP_REPO --latest" >&2
    status=1
  fi
  return "$status"
}
