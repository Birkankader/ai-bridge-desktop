#!/usr/bin/env bash
# release-desktop.sh - the update feed of the desktop app: the checks `desktop-build` makes of the
# updater configuration, and `release-desktop`, which publishes a release on GitHub.
# Sourced by scripts/build.sh and by scripts/test/release-desktop.test.sh; never run on its own.
#
# What goes where
#
#   desktop/src-tauri/tauri.updater.conf.json   the PUBLIC key and the feed address. The user makes it
#                                               from tauri.updater.conf.json.example and commits it.
#   TAURI_SIGNING_PRIVATE_KEY                   the PRIVATE key (its text, or the path of its file), from the
#   TAURI_SIGNING_PRIVATE_KEY_PASSWORD          environment only. It is never written anywhere or printed by
#                                               anything here. (`tauri build` reads no other variable for it.)
#
#   The releases of github.com/Birkankader/ai-bridge-releases, a public repository (an installed app
#   downloads without a token) that holds nothing but releases:
#     v<ver>   one release per version: ai-bridge-desktop-<ver>-windows-<arch>-setup.exe, its .sig,
#              ai-bridge-desktop-<ver>-source.txt (where the AGPL corresponding source is: the commit it
#              was built from, in the public repository RELEASE_DESKTOP_SOURCE_REPO) and, for a stable
#              release, latest.json. A beta is a prerelease, is never marked Latest and has no feed of
#              its own.
#     beta     a prerelease that holds only latest.json, the beta feed, which every beta replaces.
#
#   .../releases/latest/download/latest.json   the feed (Tauri's static format): the latest.json of the
#                                              release GitHub marks Latest. Installed apps poll it.
#   .../releases/download/beta/latest.json     the beta feed, same format, same key.
#
# Everything here is plain functions so a test can source the file and replace the one that runs the real
# build (release_desktop_build), the one that runs gh (release_desktop_gh) and the one that downloads as
# an installed app does (release_desktop_fetch).
#
# A release is for everyone, so it carries no organization ("Organization builds" in AGENTS.md): it is
# built with AI_BRIDGE_ORGANIZATION=none, and the programs are searched for what desktop/organization/
# holds before anything is prepared. That also keeps the commit its whole source.
#
# Two runs, with the user's review between them
#
#   release-desktop --notes <file>   PREPARE: build, and write the feed into dist/ as
#                                    release-<ver>.feed.json (the record). Nothing is uploaded.
#   release-desktop --publish        PUBLISH exactly what the prepare run left in dist/: no build, no
#                                    --notes.
#
# With --beta on both runs the record is dist/release-<ver>.beta.feed.json, the release is a prerelease
# and the feed that moves is the beta feed; the public feed is not touched. A version is published once,
# so a beta reaches stable as a new version.
#
# The publish run trusts nothing it did not just check: dist/ holds the installer, the .sig and the
# source link of the version of desktop/Cargo.toml, the .sig carries that version, and the record is the
# feed a prepare run writes for them (release_desktop_check_prepared). It makes the release a draft,
# which only the owner sees, downloads every file back and compares it with dist/
# (release_desktop_verify_release), and only then publishes it. Last it downloads the feed and the
# installer from the public addresses, as an installed app does, and fails if they are not what was
# built. A run that stopped on the way can be run again: a release v<ver> that holds exactly these files
# is taken up where it was left, one that holds anything else is refused and never replaced.
#
# The JSON of the updater configuration and of the feeds is read with node -e (node is required for
# the webview build anyway); the feed is written with Python, as before.

UPDATER_CONF_REL="desktop/src-tauri/tauri.updater.conf.json"
RELEASE_DESKTOP_REPO="Birkankader/ai-bridge-releases"
RELEASE_DESKTOP_BASE_URL="https://github.com/$RELEASE_DESKTOP_REPO/releases"
# The feed installed apps poll (the address in tauri.updater.conf.json.example), and the beta feed the
# app derives from it.
RELEASE_DESKTOP_FEED_URL="$RELEASE_DESKTOP_BASE_URL/latest/download/latest.json"
# The public repository a release's source link names, and the branch its commits are on.
RELEASE_DESKTOP_SOURCE_REPO="Birkankader/ai-bridge-desktop"
RELEASE_DESKTOP_SOURCE_BRANCH="main"
RELEASE_DESKTOP_SOURCE_URL="https://github.com/$RELEASE_DESKTOP_SOURCE_REPO"
RELEASE_DESKTOP_BETA_TAG="beta"
RELEASE_DESKTOP_BETA_FEED_URL="$RELEASE_DESKTOP_BASE_URL/download/$RELEASE_DESKTOP_BETA_TAG/latest.json"
# 1 for a --beta run, set by release_desktop for each run.
RELEASE_DESKTOP_BETA=0
# How often, and how many seconds apart, the publish run reads the public addresses back.
RELEASE_DESKTOP_READBACK_TRIES=6
RELEASE_DESKTOP_READBACK_WAIT=10

# ─── JSON through node ──────────────────────────────────────────────────────

# release_desktop_node <script> [argument...]: `node -e <script> -- <arguments>`. The status is the
# script's own exit status; 127, with a message, when node is not on PATH.
release_desktop_node() {
  if ! command -v node >/dev/null 2>&1; then
    echo "node is not on PATH. The release scripts read JSON with it (the Node.js the webview build needs)." >&2
    return 127
  fi
  node -e "$1" -- "${@:2}"
}

# The node scripts. Each takes its arguments from process.argv[1...], prints one line of what is wrong
# on stdout, and tells the cases apart by its exit status. They contain no single quote.

# <updater conf>: plugins.updater.requireSignedVersion === true. Exit 0 yes, 1 no, 2 not JSON.
RELEASE_DESKTOP_JS_SIGNED_VERSION='
const fs = require("fs");
const unBom = (text) => (text.charCodeAt(0) === 0xFEFF ? text.slice(1) : text);
let conf;
try {
  conf = JSON.parse(unBom(fs.readFileSync(process.argv[1], "utf8")));
} catch (error) {
  process.exit(2);
}
const updater = conf && conf.plugins && conf.plugins.updater;
process.exit(updater && updater.requireSignedVersion === true ? 0 : 1);
'

# <feed> <version> <platform> <url> <sig file>: the feed is what a prepare run writes for these facts,
# whatever its notes and the moment of its pub_date: exactly the four top-level keys release_desktop_write_feed
# writes (version, notes, pub_date, platforms), "notes" a string, "pub_date" an RFC 3339 date-time (the updater
# cannot read the feed otherwise), the version, and one platform, whose entry holds exactly the url and the
# signature (the content of the .sig file, without whitespace). Exit 0 yes; 2 not a feed (not JSON, no
# version); 3 another version (printed); 1 anything else (printed).
RELEASE_DESKTOP_JS_FEED='
const fs = require("fs");
const unBom = (text) => (text.charCodeAt(0) === 0xFEFF ? text.slice(1) : text);
const read = (file) => unBom(fs.readFileSync(file, "utf8"));
const fail = (code, message) => { console.log(message); process.exit(code); };
const [file, version, platform, url, sigFile] = process.argv.slice(1);
let feed;
try {
  feed = JSON.parse(read(file));
} catch (error) {
  fail(2, "is not JSON");
}
if (feed === null || typeof feed !== "object" || typeof feed.version !== "string" || feed.version === "") {
  fail(2, "has no \"version\"");
}
if (feed.version !== version) fail(3, feed.version);
const topKeys = Object.keys(feed).sort();
if (topKeys.join(",") !== "notes,platforms,pub_date,version") {
  fail(1, "its top-level keys are [" + Object.keys(feed).join(", ") + "], and a prepare run writes exactly notes, platforms, pub_date and version");
}
if (typeof feed.notes !== "string") fail(1, "its \"notes\" is not a string");
const daysIn = (year, month) => [31, year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0) ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1];
const stamp = typeof feed.pub_date === "string"
  ? /^(\d{4})-(\d{2})-(\d{2})[Tt](\d{2}):(\d{2}):(\d{2})(?:\.\d+)?(?:[Zz]|[+-](\d{2}):(\d{2}))$/.exec(feed.pub_date)
  : null;
const [year, month, day, hour, minute, second, offsetHour, offsetMinute] = stamp === null ? [] : stamp.slice(1).map((part) => (part === undefined ? 0 : Number(part)));
if (stamp === null || month < 1 || month > 12 || day < 1 || day > daysIn(year, month) || hour > 23 || minute > 59 || second > 59 || offsetHour > 23 || offsetMinute > 59) {
  fail(1, "its \"pub_date\" is " + JSON.stringify(feed.pub_date) + ", not an RFC 3339 date-time such as 2026-01-31T09:30:00Z");
}
const platforms = feed.platforms;
if (platforms === null || typeof platforms !== "object" || Array.isArray(platforms)) {
  fail(1, "it has no \"platforms\" table");
}
const names = Object.keys(platforms);
if (names.length !== 1 || names[0] !== platform) {
  fail(1, "its platforms are [" + names.join(", ") + "], and a release of this installer has only " + platform);
}
const entry = platforms[platform];
const keys = entry !== null && typeof entry === "object" ? Object.keys(entry).sort().join(",") : "";
if (keys !== "signature,url") fail(1, "its " + platform + " entry must hold only a signature and a url");
if (entry.url !== url) fail(1, "its " + platform + " url is " + JSON.stringify(entry.url) + ", not " + url);
const signature = read(sigFile).split(/\s+/).join("");
if (entry.signature !== signature) fail(1, "its " + platform + " signature is not the content of the installer .sig file");
'

# <.sig file> <version>: the .sig is the base64 of a minisign signature file, whose trusted comment
# carries the signed version as a tab separated field, version:<ver> (the Tauri CLI writes it, and with
# requireSignedVersion the updater refuses an update whose signed version is missing or is not the
# announced one). The comment must carry exactly one version: field, and it must be that version: with
# two, the one the updater reads is not necessarily the one that was checked. Exit 0 yes; 2 not a
# signature; 1 not exactly one version:<ver> in it (printed).
RELEASE_DESKTOP_JS_SIGNED_FILE_VERSION='
const fs = require("fs");
const unBom = (text) => (text.charCodeAt(0) === 0xFEFF ? text.slice(1) : text);
const fail = (code, message) => { console.log(message); process.exit(code); };
const [file, version] = process.argv.slice(1);
const text = unBom(fs.readFileSync(file, "utf8")).split(/\s+/).join("");
if (!/^[A-Za-z0-9+\/]+={0,2}$/.test(text)) fail(2, "is not base64 text");
const decoded = Buffer.from(text, "base64").toString("utf8");
const line = decoded.split(/\r?\n/).find((candidate) => candidate.startsWith("trusted comment:"));
if (line === undefined) fail(2, "does not decode to a minisign signature (it has no trusted comment)");
const fields = line.slice("trusted comment:".length).replace(/^ /, "").split("\t");
const signed = fields.filter((field) => field.startsWith("version:"));
if (signed.length === 1 && signed[0] === "version:" + version) process.exit(0);
fail(1, signed.length === 0
  ? "its signed (trusted) comment carries no version:" + version
  : signed.length === 1
    ? "its signed (trusted) comment carries " + signed[0] + ", not version:" + version
    : "its signed (trusted) comment carries " + signed.length + " version fields (" + signed.join(", ") + "), and must carry exactly one, version:" + version);
'

# ─── The updater configuration (also used by desktop-build) ─────────────────

# True when a signing key is configured. Only whether it is set is looked at; its value never is.
# `tauri build` reads TAURI_SIGNING_PRIVATE_KEY (the key text, or the path of the key file) and
# ignores TAURI_SIGNING_PRIVATE_KEY_PATH, which only `tauri signer sign` knows.
updater_signing_key_present() {
  [[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]
}

# The public key a tauri.updater.conf.json holds, '' when it has none.
updater_conf_pubkey() {
  sed -nE 's/.*"pubkey"[[:space:]]*:[[:space:]]*"([^"]*)".*/\1/p' "$1" | head -1
}

# updater_conf_check <file>: the file must hold a real public key, and must switch
# "requireSignedVersion" on. The example's placeholder is a sentence, a real key is one line of
# base64, so a copy that was never filled in is refused here and not after a ten-minute build.
# (The endpoints are checked by the app itself: a section it cannot read switches updates off and
# says why in the log.)
#
# requireSignedVersion makes the updater compare the version the feed announces with the one the
# signature itself carries (the Tauri CLI writes `version:<ver>` into the signed trusted comment of
# every update it signs). The feed is not signed, so without it a response that pairs a new version
# number with an older release's valid signature would be installed as a downgrade.
updater_conf_check() {
  local file="$1" pubkey
  pubkey="$(updater_conf_pubkey "$file")"
  if [[ -z "$pubkey" ]]; then
    echo "$file has no \"pubkey\" under plugins.updater." >&2
    return 1
  fi
  if [[ ! "$pubkey" =~ ^[A-Za-z0-9+/=]{40,}$ ]]; then
    echo "$file does not hold a public key yet (the \"pubkey\" is still the example's text)." >&2
    echo "Make a key pair with: pnpm -C desktop tauri signer generate -w <a path outside the repository>" >&2
    echo "and paste the contents of the .pub file it writes into \"pubkey\"." >&2
    return 1
  fi
  # The key must be the one the updater reads: plugins.updater.requireSignedVersion, as the JSON
  # says it, not the text anywhere in the file (a "requireSignedVersion": true in another section,
  # or inside a string, does nothing).
  local status=0
  release_desktop_node "$RELEASE_DESKTOP_JS_SIGNED_VERSION" "$file" >/dev/null || status=$?
  case "$status" in
    0) ;;
    2)
      echo "$file is not valid JSON, so \"requireSignedVersion\" under plugins.updater cannot be read." >&2
      return 1
      ;;
    1)
      echo "$file must set \"requireSignedVersion\": true under plugins.updater." >&2
      echo "Without it a feed could pair a new version number with an older release's valid signature (a downgrade)." >&2
      echo "Copy the line from $UPDATER_CONF_REL.example." >&2
      return 1
      ;;
    *) return 1 ;;
  esac
}

# ─── release-desktop ────────────────────────────────────────────────────────

release_desktop_usage() {
  echo "Usage: bash ./scripts/build.sh release-desktop --notes <file> [--beta]   (prepare: build, and write the feed into dist/)" >&2
  echo "       bash ./scripts/build.sh release-desktop --publish [--beta]        (publish what was prepared, on GitHub)" >&2
}

# release_desktop_build <root>: the signed installer and its .sig, in <root>/dist, for no organization.
release_desktop_build() {
  AI_BRIDGE_ORGANIZATION=none bash "$1/scripts/build.sh" desktop-build
}

# release_desktop_check_no_organization <root>: the programs the installer holds (as built, before they
# are compressed into it) name no server, address or agent of desktop/organization/. The message says
# which entry was found, not its value. Nothing to look for without that folder.
release_desktop_check_no_organization() {
  local root="$1" folder="$1/desktop/organization" release program line key value agent programs=() found=()
  if [[ ! -d "$folder" ]]; then return 0; fi
  release="${CARGO_TARGET_DIR:-$root/desktop/target}/release"
  for program in "$release/ai-bridge-desktop.exe" "$release/ai-bridge-agent-tools.exe" "$release/aib.exe"; do
    if [[ -f "$program" ]]; then programs+=("$program"); fi
  done
  if [[ ${#programs[@]} -eq 0 ]]; then
    echo "The build left no program in $release, so it cannot be checked that it carries nothing of desktop/organization/." >&2
    return 1
  fi
  if [[ -f "$folder/organization.env" ]]; then
    while IFS= read -r line || [[ -n "$line" ]]; do
      line="${line%$'\r'}"
      key="${line%%=*}"
      case "$key" in
        AI_BRIDGE_ORG_GATEWAY | AI_BRIDGE_ORG_JIRA_URL | AI_BRIDGE_ORG_BITBUCKET_URL | AI_BRIDGE_ORG_CONFLUENCE_URL | AI_BRIDGE_ORG_OFFICE_URL | AI_BRIDGE_ORG_BUG_REPORT_TO) ;;
        *) continue ;;
      esac
      # The host alone, or the mail address.
      value="${line#*=}"
      value="${value//[\"\' ]/}"
      value="${value#*://}"
      value="${value%%/*}"
      if [[ -n "$value" ]] && LC_ALL=C grep -aqF -- "$value" "${programs[@]}"; then found+=("$key"); fi
    done < "$folder/organization.env"
  fi
  for agent in "$folder"/agents/*.md; do
    if [[ ! -f "$agent" ]]; then continue; fi
    value="${agent##*/}"
    if LC_ALL=C grep -aqF -- "${value%.md}" "${programs[@]}"; then found+=("agents/$value"); fi
  done
  if [[ ${#found[@]} -gt 0 ]]; then
    echo "The programs carry what desktop/organization/ holds, and a release is for everyone:" >&2
    printf '  %s\n' "${found[@]}" >&2
    return 1
  fi
}

# ─── The source a release links to ──────────────────────────────────────────
# The AGPL asks that whoever gets the program can get its corresponding source as easily; a link to the
# exact commit in a public repository, next to the program, does that (section 6d). Both releases use
# these, the app's and the office server's (release-office-server.sh).

# release_desktop_source_text <version> <commit>: the file that says where the app's source is.
release_desktop_source_text() {
  cat <<SOURCE
AI Bridge $1 is free software under the GNU Affero General Public License, version 3.

Its corresponding source is the commit it was built from:

    $RELEASE_DESKTOP_SOURCE_URL/tree/$2

The same as a download:

    $RELEASE_DESKTOP_SOURCE_URL/archive/$2.zip

README.md there says what is needed to build it; the installer is built on Windows with:

    bash ./scripts/build.sh wv-install
    bash ./scripts/build.sh desktop-build
SOURCE
}

# release_desktop_source_commit <file> <version> <text function>: the commit <file> links to. Fails when the
# file is not, byte for byte, the one a prepare run writes for that commit and version.
release_desktop_source_commit() {
  local commit
  commit="$(grep -oE '/tree/[0-9a-f]{40}$' "$1" 2> /dev/null | head -1)"
  commit="${commit#/tree/}"
  if [[ -z "$commit" ]] || ! cmp -s "$1" <("$3" "$2" "$commit"); then
    echo "${1##*/} is not the link to the source that a prepare run writes for $2." >&2
    return 1
  fi
  echo "$commit"
}

# release_desktop_head <root>: the commit this checkout is, when it is exactly that commit: no changed and
# no untracked file, or the link would name other source than what is built.
release_desktop_head() {
  local changed
  changed="$(git -C "$1" status --porcelain)" || return 1
  if [[ -n "$changed" ]]; then
    echo "This repository has changes that are not committed. A release links to the commit it was built from as its source, so commit them (or put them away) first:" >&2
    printf '%s\n' "$changed" | head -20 >&2
    return 1
  fi
  git -C "$1" rev-parse HEAD
}

# release_desktop_check_not_moved <root> <commit>: the checkout is still <commit> after the build.
release_desktop_check_not_moved() {
  local after
  after="$(release_desktop_head "$1")" || return 1
  if [[ "$after" != "$2" ]]; then
    echo "This checkout moved from $2 to $after while the program was built, so it is not known which of them it is. Prepare the release again." >&2
    return 1
  fi
}

# release_desktop_check_source_public <commit>: the commit is on the public repository's main branch, so it
# stays there, and its page opens without an account.
release_desktop_check_source_public() {
  local commit="$1" status page
  # Compared with main: "identical" is its head, "behind" an older commit of it.
  if ! status="$(release_desktop_gh api "repos/$RELEASE_DESKTOP_SOURCE_REPO/compare/$RELEASE_DESKTOP_SOURCE_BRANCH...$commit" --jq .status)" \
    || [[ "${status//$'\r'/}" != identical && "${status//$'\r'/}" != behind ]]; then
    echo "Commit $commit is not on the $RELEASE_DESKTOP_SOURCE_BRANCH branch of $RELEASE_DESKTOP_SOURCE_REPO, and the release links to it as the source. Push it there first." >&2
    return 1
  fi
  page="$(mktemp)" || return 1
  if ! release_desktop_fetch "$RELEASE_DESKTOP_SOURCE_URL/tree/$commit" "$page" 2> /dev/null; then
    rm -f "$page"
    echo "$RELEASE_DESKTOP_SOURCE_URL/tree/$commit does not open without an account, and it is the source the release links to. $RELEASE_DESKTOP_SOURCE_REPO must be public." >&2
    return 1
  fi
  rm -f "$page"
}

# The `windows-<arch>` platform key of the feed for the architecture in an installer's name.
release_desktop_platform() {
  case "$1" in
    x64) echo "windows-x86_64" ;;
    arm64) echo "windows-aarch64" ;;
    *) echo "No update platform for architecture '$1'." >&2; return 1 ;;
  esac
}

# The feed platform of an installer, by its file name (ai-bridge-desktop-<ver>-windows-<arch>-setup.exe).
release_desktop_setup_platform() {
  local arch="${1%-setup.exe}"
  release_desktop_platform "${arch##*-}"
}

# release_desktop_sig_check <.sig file> <version>: the signature carries version:<version> in its signed
# comment. A signature without it is refused by every installed app (requireSignedVersion), so a release
# that has one is stopped here, not found out by the users.
release_desktop_sig_check() {
  local sig="$1" version="$2" out status=0
  out="$(release_desktop_node "$RELEASE_DESKTOP_JS_SIGNED_FILE_VERSION" "$sig" "$version" 2>&1)" || status=$?
  out="${out//$'\r'/}"
  case "$status" in
    0) return 0 ;;
    1)
      echo "${sig##*/} does not sign version $version: $out." >&2
      echo "The updater requires the signed version (requireSignedVersion), so installed apps would refuse this update." >&2
      ;;
    2) echo "${sig##*/} cannot be a Tauri signature: it $out." >&2 ;;
    *) printf '%s\n' "$out" >&2 ;;
  esac
  return 1
}

# release_desktop_gh <argument...>: gh, as the account it is logged in to. 127, with a message, when gh is
# not on PATH.
release_desktop_gh() {
  if ! command -v gh >/dev/null 2>&1; then
    echo "gh (the GitHub CLI) is not on PATH. A release is published with it, as the account it is logged in to." >&2
    return 127
  fi
  gh "$@"
}

# release_desktop_fetch <url> <file>: download <url> into <file> as an installed app does: no token,
# redirects followed, and an HTTP error is a failure.
release_desktop_fetch() {
  if ! command -v curl >/dev/null 2>&1; then
    echo "curl is not on PATH. The publish run reads the public feed and installer back with it." >&2
    return 127
  fi
  curl -fsSL --max-time 300 -o "$2" "$1"
}

# release_desktop_asset_url <version> <file name>: where a file of release v<version> is downloaded from.
release_desktop_asset_url() {
  echo "$RELEASE_DESKTOP_BASE_URL/download/v$1/$2"
}

# release_desktop_record <root> <version>: the feed the prepare run of this channel writes.
release_desktop_record() {
  if [[ "$RELEASE_DESKTOP_BETA" == 1 ]]; then
    echo "$1/dist/release-$2.beta.feed.json"
  else
    echo "$1/dist/release-$2.feed.json"
  fi
}

# <feed> <out>: the "notes" of a feed, as they are, into <out> (the text of the GitHub release).
RELEASE_DESKTOP_JS_NOTES='
const fs = require("fs");
const unBom = (text) => (text.charCodeAt(0) === 0xFEFF ? text.slice(1) : text);
const [feed, out] = process.argv.slice(1);
fs.writeFileSync(out, JSON.parse(unBom(fs.readFileSync(feed, "utf8"))).notes);
'

# release_desktop <root> <version> --notes <file> [--beta]
# release_desktop <root> <version> --publish [--beta]
#
# The prepare run (--notes), in this order. Every check that can refuse comes before the long build, and
# nothing is uploaded.
#   1. this checkout is exactly one commit (release_desktop_head), which the release links to as its source;
#   2. a signing key and tauri.updater.conf.json exist;
#   3. the releases repository can be published to, has no release v<ver> yet and no newer release of
#      this channel, and the commit is public (release_desktop_check_source_public);
#   4. desktop-build for no organization (setup + .sig); the .sig must sign version <ver>, the programs
#      must carry nothing of desktop/organization/, and the checkout must still be that commit;
#   5. the link to the source is written into dist/;
#   6. the feed is written into dist/ (the record): release-<ver>.feed.json, or with --beta
#      release-<ver>.beta.feed.json;
#   7. what was written is printed.
# The setup, .sig, source link and record stay in dist/ for the user to review and for the publish run.
#
# The publish run (--publish) builds nothing and takes no --notes; see release_desktop_publish_run.
release_desktop() {
  local root="$1" version="$2"
  shift 2
  local notes="" notes_given=0 publish=0
  RELEASE_DESKTOP_BETA=0
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --publish) publish=1 ;;
      --beta) RELEASE_DESKTOP_BETA=1 ;;
      --notes)
        shift
        notes="${1:-}"
        notes_given=1
        ;;
      -*) echo "Unknown option: $1" >&2; release_desktop_usage; return 1 ;;
      *)
        echo "release-desktop takes no folder: a release goes to GitHub ($RELEASE_DESKTOP_REPO), not into a website checkout." >&2
        release_desktop_usage
        return 1
        ;;
    esac
    shift || true
  done
  if [[ "$publish" == 1 && "$notes_given" == 1 ]]; then
    echo "--notes is for the prepare run; --publish publishes what that run left, with the notes it wrote into the feed." >&2
    release_desktop_usage
    return 1
  fi
  if [[ "$publish" == 1 ]]; then
    release_desktop_publish_run "$root" "$version"
    return
  fi
  if [[ -z "$notes" ]]; then
    release_desktop_usage
    return 1
  fi
  if [[ ! -f "$notes" || -z "$(tr -d '[:space:]' < "$notes")" ]]; then
    echo "The release notes file '$notes' is missing or empty." >&2
    return 1
  fi
  notes="$(cd "$(dirname "$notes")" && pwd)/$(basename "$notes")"

  # 1. The commit is the corresponding source.
  local commit
  commit="$(release_desktop_head "$root")" || return 1

  # 2. The keys.
  if ! updater_signing_key_present; then
    echo "TAURI_SIGNING_PRIVATE_KEY is not set: the update cannot be signed." >&2
    echo "The private key is made once with: pnpm -C desktop tauri signer generate -w <a path outside the repository>" >&2
    return 1
  fi
  if [[ ! -f "$root/$UPDATER_CONF_REL" ]]; then
    echo "$UPDATER_CONF_REL does not exist: the build would have no public key and no feed." >&2
    echo "Copy $UPDATER_CONF_REL.example to it and paste the public key in." >&2
    return 1
  fi
  updater_conf_check "$root/$UPDATER_CONF_REL" || return 1

  # 3. GitHub, before the build: a version is published once, and a feed never moves back.
  release_desktop_check_repository || return 1
  release_desktop_list_releases || return 1
  release_desktop_find "v$version"
  if [[ "$FOUND_COUNT" -gt 0 ]]; then
    echo "$RELEASE_DESKTOP_REPO already has a release v$version ($FOUND_STATE). A version is published once: raise the version in desktop/Cargo.toml (desktop-version) instead." >&2
    if [[ "$FOUND_DRAFT" == true ]]; then
      echo "If it is the draft of a publish run that stopped, publish again (bash ./scripts/build.sh release-desktop --publish), or delete the draft yourself: gh release delete v$version --repo $RELEASE_DESKTOP_REPO --yes" >&2
    fi
    return 1
  fi
  release_desktop_check_not_older "$version" || return 1
  release_desktop_check_source_public "$commit" || return 1

  # 4 and 5. The outputs of an earlier run must not be mistaken for this one's.
  mkdir -p "$root/dist"
  rm -f "$root/dist/ai-bridge-desktop-$version"-windows-*-setup.exe \
    "$root/dist/ai-bridge-desktop-$version"-windows-*-setup.exe.sig \
    "$root/dist/ai-bridge-desktop-$version-source.txt" \
    "$root/dist/release-$version.feed.json" \
    "$root/dist/release-$version.beta.feed.json"
  release_desktop_build "$root" || return 1

  local setup sig source
  setup="$(find "$root/dist" -maxdepth 1 -name "ai-bridge-desktop-$version-windows-*-setup.exe" | head -1)"
  source="$root/dist/ai-bridge-desktop-$version-source.txt"
  if [[ -z "$setup" || ! -f "$setup" ]]; then
    echo "desktop-build left no ai-bridge-desktop-$version-windows-<arch>-setup.exe in dist/." >&2
    return 1
  fi
  sig="$setup.sig"
  if [[ ! -f "$sig" || -z "$(tr -d '[:space:]' < "$sig")" ]]; then
    echo "desktop-build left no signature next to the installer (${sig##*/}); the build was not signed." >&2
    return 1
  fi
  release_desktop_sig_check "$sig" "$version" || return 1
  release_desktop_check_no_organization "$root" || return 1
  release_desktop_check_not_moved "$root" "$commit" || return 1
  release_desktop_source_text "$version" "$commit" > "$source" || return 1

  # 6. The feed.
  local platform setup_name record url
  setup_name="${setup##*/}"
  platform="$(release_desktop_setup_platform "$setup_name")" || return 1
  record="$(release_desktop_record "$root" "$version")"
  url="$(release_desktop_asset_url "$version" "$setup_name")"
  release_desktop_write_feed "$record" "$version" "$notes" "$platform" "$url" "$sig" || return 1

  # 7. What was written.
  local publish_flags="--publish" kind="release"
  if [[ "$RELEASE_DESKTOP_BETA" == 1 ]]; then
    publish_flags="--publish --beta"
    kind="beta"
  fi
  echo "Prepared $kind $version in dist/:"
  echo "  $setup_name"
  echo "  $setup_name.sig"
  echo "  ${source##*/}  ($RELEASE_DESKTOP_SOURCE_URL/tree/$commit)"
  echo "  ${record##*/}  (the feed: $platform -> $url)"
  echo "Nothing was uploaded. Review the files and the notes in the feed, then publish exactly these files (no build, no --notes) with:"
  echo "  bash ./scripts/build.sh release-desktop $publish_flags"
  echo "Keep dist/ as it is until then: the publish run checks these files and uploads them."
}

# release_desktop_write_feed <latest.json> <version> <notes-file> <platform> <url> <sig-file>
# Tauri's static feed format. The signature is the content of the .sig file, as one line.
release_desktop_write_feed() {
  local feed="$1" version="$2" notes="$3" platform="$4" url="$5" sigfile="$6"
  resolve_python
  mkdir -p "$(dirname "$feed")"
  "${PYTHON[@]}" - "$feed" "$version" "$notes" "$platform" "$url" "$sigfile" <<'PY'
import datetime
import json
import pathlib
import sys

feed, version, notes_file, platform, url, sig_file = sys.argv[1:7]
notes = pathlib.Path(notes_file).read_text(encoding='utf-8').strip()
signature = ''.join(pathlib.Path(sig_file).read_text(encoding='utf-8').split())
document = {
    'version': version,
    'notes': notes,
    'pub_date': datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ'),
    'platforms': {platform: {'signature': signature, 'url': url}},
}
with open(feed, 'w', encoding='utf-8', newline='\n') as out:
    json.dump(document, out, ensure_ascii=False, indent=2)
    out.write('\n')
PY
}

# release_desktop_feed_has_problem <feed file> <version> <platform> <url> <sig file>: succeeds when the
# feed has something wrong, with the text of it in FEED_PROBLEM, and fails when the feed is what a prepare
# run writes for these facts, apart from its notes and date (see RELEASE_DESKTOP_JS_FEED).
FEED_PROBLEM=""
release_desktop_feed_has_problem() {
  local out status=0
  out="$(release_desktop_node "$RELEASE_DESKTOP_JS_FEED" "$@" 2>&1)" || status=$?
  out="${out//$'\r'/}"
  case "$status" in
    0) return 1 ;;
    2) FEED_PROBLEM="cannot be read as the update feed (it $out)" ;;
    3) FEED_PROBLEM="says version $out, but the installer and desktop/Cargo.toml say $2" ;;
    1) FEED_PROBLEM="is not the feed a prepare run writes for this release: $out" ;;
    *) FEED_PROBLEM="cannot be checked: $out" ;;
  esac
  return 0
}

# ─── The releases repository ────────────────────────────────────────────────

# release_desktop_check_repository: the releases repository exists, is public (an installed app downloads
# the feed and the installer without a token) and has a commit (a release needs a tag, a tag a commit).
release_desktop_check_repository() {
  local facts
  if ! facts="$(release_desktop_gh repo view "$RELEASE_DESKTOP_REPO" --json visibility,isEmpty --jq '.visibility + " " + (.isEmpty | tostring)')"; then
    echo "gh could not read the repository $RELEASE_DESKTOP_REPO. If it does not exist yet, make it once with:" >&2
    echo "  gh repo create $RELEASE_DESKTOP_REPO --public --add-readme" >&2
    return 1
  fi
  facts="${facts//$'\r'/}"
  case "$facts" in
    "PUBLIC false") return 0 ;;
    "PUBLIC true")
      echo "$RELEASE_DESKTOP_REPO has no commit yet, and a release needs one for its tag. Give it a README (gh repo create --add-readme does)." >&2
      ;;
    *)
      echo "$RELEASE_DESKTOP_REPO must be public, and gh says '$facts': installed apps download the feed and the installer without a token." >&2
      ;;
  esac
  return 1
}

# Every release of the releases repository, one line each: its tag, draft and prerelease (true or false),
# tab separated.
RELEASES_LISTING=""
# release_desktop_list_releases: read RELEASES_LISTING. Drafts are listed too (the owner sees them), so
# a tag that is not in it has no release: an empty list is an answer, not a failure to ask.
release_desktop_list_releases() {
  RELEASES_LISTING=""
  if ! RELEASES_LISTING="$(release_desktop_gh api --paginate "repos/$RELEASE_DESKTOP_REPO/releases?per_page=100" \
    --jq '.[] | [.tag_name, (.draft | tostring), (.prerelease | tostring)] | @tsv')"; then
    RELEASES_LISTING=""
    echo "gh could not list the releases of $RELEASE_DESKTOP_REPO." >&2
    return 1
  fi
  RELEASES_LISTING="${RELEASES_LISTING//$'\r'/}"
}

# release_desktop_find <tag>: the releases of RELEASES_LISTING named <tag>. FOUND_COUNT is how many (drafts
# can share a tag), FOUND_DRAFT and FOUND_PRERELEASE are the flags of the last one (true or false), and
# FOUND_STATE says what it is in words.
FOUND_COUNT=0
FOUND_DRAFT=""
FOUND_PRERELEASE=""
FOUND_STATE=""
release_desktop_find() {
  local tag="$1" name draft prerelease
  FOUND_COUNT=0
  FOUND_DRAFT=""
  FOUND_PRERELEASE=""
  FOUND_STATE="none"
  while IFS=$'\t' read -r name draft prerelease; do
    if [[ -n "$name" && "$name" == "$tag" ]]; then
      FOUND_COUNT=$((FOUND_COUNT + 1))
      FOUND_DRAFT="$draft"
      FOUND_PRERELEASE="$prerelease"
    fi
  done <<< "$RELEASES_LISTING"
  if [[ "$FOUND_COUNT" -gt 0 ]]; then
    case "$FOUND_DRAFT-$FOUND_PRERELEASE" in
      true-true) FOUND_STATE="a draft of a beta" ;;
      true-*) FOUND_STATE="a draft" ;;
      *-true) FOUND_STATE="a published beta" ;;
      *) FOUND_STATE="a published release" ;;
    esac
  fi
}

# release_desktop_newest <true|false>: the highest version among the published releases v<version> that
# are betas (true) or not (false), by `sort -V`; nothing when there is none.
release_desktop_newest() {
  local kind="$1" name draft prerelease
  while IFS=$'\t' read -r name draft prerelease; do
    if [[ "$name" == v* && "$draft" == false && "$prerelease" == "$kind" ]]; then
      printf '%s\n' "${name#v}"
    fi
  done <<< "$RELEASES_LISTING" | sort -V | tail -1
}

# release_desktop_check_not_older <version>: no published release of this channel is newer than <version>.
# Publishing an older version would move the feed back: installed apps would not take it, and new
# installs would be offered nothing newer than it.
release_desktop_check_not_older() {
  local version="$1" kind=false newest name="release"
  if [[ "$RELEASE_DESKTOP_BETA" == 1 ]]; then
    kind=true
    name="beta"
  fi
  newest="$(release_desktop_newest "$kind")"
  if [[ -n "$newest" && "$newest" != "$version" && "$(printf '%s\n' "$newest" "$version" | sort -V | tail -1)" == "$newest" ]]; then
    echo "$RELEASE_DESKTOP_REPO has a newer $name, v$newest, than $version; a feed is never moved back. Raise the version in desktop/Cargo.toml (desktop-version)." >&2
    return 1
  fi
}

# ─── release-desktop --publish ──────────────────────────────────────────────

# What release_desktop_check_prepared found in dist/, for the publish run.
PREPARED_SETUP=""
PREPARED_SIG=""
PREPARED_SOURCE=""
PREPARED_COMMIT=""
PREPARED_RECORD=""

# release_desktop_check_prepared <root> <version>: dist/ holds what the prepare run of this channel left for
# <version> (the caller passes the version of desktop/Cargo.toml):
#   * the record of this channel, and not the other channel's as well: a version is published as what it
#     was prepared as;
#   * exactly one installer of <version>, its .sig, which carries version:<version> in its signed comment,
#     and the link to the source, as a prepare run writes it;
#   * a record that is the feed a prepare run writes for these facts: this installer's platform and no
#     other, the address of the installer in release v<version>, the content of the .sig, exactly the keys
#     a prepare run writes (see RELEASE_DESKTOP_JS_FEED).
release_desktop_check_prepared() {
  local root="$1" version="$2" record other prepared_as flags prepare_flags="" setup="" count=0 candidate platform url source commit
  PREPARED_SETUP=""
  PREPARED_SIG=""
  PREPARED_SOURCE=""
  PREPARED_COMMIT=""
  PREPARED_RECORD=""
  record="$(release_desktop_record "$root" "$version")"
  if [[ "$RELEASE_DESKTOP_BETA" == 1 ]]; then
    other="$root/dist/release-$version.feed.json"
    prepared_as="a stable release"
    flags="--publish"
    prepare_flags=" --beta"
  else
    other="$root/dist/release-$version.beta.feed.json"
    prepared_as="a beta"
    flags="--publish --beta"
  fi
  if [[ ! -f "$record" ]]; then
    if [[ -f "$other" ]]; then
      echo "Version $version was prepared as $prepared_as (dist/${other##*/}), and is published as what it was prepared as:" >&2
      echo "  bash ./scripts/build.sh release-desktop $flags" >&2
    else
      echo "Nothing is prepared for $version: dist/${record##*/} does not exist." >&2
      echo "Run the prepare step first: bash ./scripts/build.sh release-desktop --notes <file>$prepare_flags" >&2
    fi
    return 1
  fi
  if [[ -f "$other" ]]; then
    echo "dist/ holds a feed of $version for both channels (${record##*/} and ${other##*/}), and a prepare run leaves one. Prepare the release again." >&2
    return 1
  fi
  for candidate in "$root/dist/ai-bridge-desktop-$version-windows-"*"-setup.exe"; do
    if [[ -f "$candidate" ]]; then
      setup="$candidate"
      count=$((count + 1))
    fi
  done
  if [[ "$count" -ne 1 ]]; then
    echo "dist/ must hold exactly one ai-bridge-desktop-$version-windows-<arch>-setup.exe, and holds $count. Prepare the release again." >&2
    return 1
  fi
  if [[ ! -f "$setup.sig" || -z "$(tr -d '[:space:]' < "$setup.sig")" ]]; then
    echo "dist/${setup##*/}.sig does not exist or is empty. Prepare the release again." >&2
    return 1
  fi
  source="$root/dist/ai-bridge-desktop-$version-source.txt"
  if [[ ! -f "$source" ]]; then
    echo "dist/${source##*/} does not exist. Do not clear dist/ between the two runs; prepare the release again." >&2
    return 1
  fi
  if ! commit="$(release_desktop_source_commit "$source" "$version" release_desktop_source_text)"; then
    echo "Prepare the release again." >&2
    return 1
  fi
  # The signature is for this version: every installed app checks the version inside it.
  release_desktop_sig_check "$setup.sig" "$version" || return 1
  platform="$(release_desktop_setup_platform "${setup##*/}")" || return 1
  url="$(release_desktop_asset_url "$version" "${setup##*/}")"
  if release_desktop_feed_has_problem "$record" "$version" "$platform" "$url" "$setup.sig"; then
    echo "dist/${record##*/}, the feed the prepare run wrote, $FEED_PROBLEM." >&2
    echo "Refusing to publish a feed that was edited after the prepare run, or is not this release's. Prepare the release again." >&2
    return 1
  fi
  PREPARED_SETUP="$setup"
  PREPARED_SIG="$setup.sig"
  PREPARED_SOURCE="$source"
  PREPARED_COMMIT="$commit"
  PREPARED_RECORD="$record"
}

# release_desktop_publish_run <root> <version>: the --publish run. In this order, and the first thing wrong
# refuses it, with the reason:
#   1. dist/ holds what the prepare run of this channel left (release_desktop_check_prepared);
#   2. the releases repository can be published to, no release of this channel there is newer, a release
#      v<ver> that exists already is of this channel and is the only one of its tag, and the commit the
#      source link names is public;
#   3. release v<ver> is made, as a draft that only the owner sees, with the files: the installer, its
#      .sig, the source link and, for a stable release, the feed as latest.json, its tag to be put on a
#      commit of its own (release_desktop_dated_commit). A release that exists is taken up as it is;
#   4. the release holds exactly these files, byte for byte (release_desktop_verify_release); a draft this
#      run made and could not verify is deleted, and a release that exists is never replaced;
#   5. a draft is published: a stable release is marked Latest, which moves the public feed in one step; a
#      beta is a prerelease and never Latest. A release that was published already is left as it is;
#   6. on a beta, the latest.json of the release tagged beta is replaced (release_desktop_update_beta_feed);
#   7. the feed and the installer are downloaded from the public addresses, as an installed app does, and
#      must be the record and the installer of dist/ (release_desktop_read_back).
release_desktop_publish_run() {
  local root="$1" version="$2"
  local tag="v$2" kind=false scratch created=0 feed_url status=0 target assets=() create=() edit=()
  release_desktop_check_prepared "$root" "$version" || return 1
  release_desktop_check_repository || return 1
  release_desktop_list_releases || return 1
  release_desktop_check_not_older "$version" || return 1
  if [[ "$RELEASE_DESKTOP_BETA" == 1 ]]; then kind=true; fi
  release_desktop_find "$tag"
  if [[ "$FOUND_COUNT" -gt 1 ]]; then
    echo "$RELEASE_DESKTOP_REPO has $FOUND_COUNT releases tagged $tag (drafts can share a tag). Delete the drafts that are not this release yourself (gh release list --repo $RELEASE_DESKTOP_REPO), then publish again." >&2
    return 1
  fi
  if [[ "$FOUND_COUNT" == 1 && "$FOUND_PRERELEASE" != "$kind" ]]; then
    echo "$RELEASE_DESKTOP_REPO already has a release $tag, $FOUND_STATE. A version is published once, and a beta reaches stable as a new version." >&2
    return 1
  fi
  release_desktop_check_source_public "$PREPARED_COMMIT" || return 1

  if ! scratch="$(mktemp -d)"; then
    echo "This run could not make a temp folder: check TMPDIR. Nothing was uploaded." >&2
    return 1
  fi
  # The feed is uploaded under the name installed apps ask for.
  if ! cp "$PREPARED_RECORD" "$scratch/latest.json"; then
    rm -rf "$scratch"
    return 1
  fi
  assets=("$PREPARED_SETUP" "$PREPARED_SIG" "$PREPARED_SOURCE")
  if [[ "$RELEASE_DESKTOP_BETA" == 0 ]]; then assets+=("$scratch/latest.json"); fi
  echo "Publishing $tag to $RELEASE_DESKTOP_REPO, exactly as it was prepared:"
  printf '  %s\n' "${assets[@]##*/}"

  # 3. The draft.
  if [[ "$FOUND_COUNT" == 0 ]]; then
    created=1
    if ! release_desktop_node "$RELEASE_DESKTOP_JS_NOTES" "$PREPARED_RECORD" "$scratch/notes.md"; then
      echo "The notes of dist/${PREPARED_RECORD##*/} could not be read. Nothing was uploaded." >&2
      rm -rf "$scratch"
      return 1
    fi
    # On GitHub only: the notes in the feed, which the app shows, stay as they were written.
    printf '\n\nFree software under the GNU AGPL v3. The source of this version: %s\n' \
      "$RELEASE_DESKTOP_SOURCE_URL/tree/$PREPARED_COMMIT" >> "$scratch/notes.md"
    if ! target="$(release_desktop_dated_commit "$tag")"; then
      rm -rf "$scratch"
      return 1
    fi
    create=(release create "$tag" --repo "$RELEASE_DESKTOP_REPO" --draft --target "$target" --notes-file "$scratch/notes.md")
    if [[ "$RELEASE_DESKTOP_BETA" == 1 ]]; then
      create+=(--title "AI Bridge $version (beta)" --prerelease)
    else
      create+=(--title "AI Bridge $version")
    fi
    if ! release_desktop_gh "${create[@]}" "${assets[@]}"; then
      echo "gh could not make release $tag a draft with its files." >&2
      release_desktop_drop_own_draft "$tag"
      rm -rf "$scratch"
      return 1
    fi
    FOUND_DRAFT=true
  else
    echo "Release $tag exists already ($FOUND_STATE): it is taken up if it holds exactly these files."
  fi

  # 4. What the release holds.
  if ! release_desktop_verify_release "$tag" "$scratch" "${assets[@]}"; then
    if [[ "$created" == 1 ]]; then
      release_desktop_drop_own_draft "$tag"
    else
      echo "Nothing was changed: a release that exists is never replaced. If it is a draft a publish run left, delete it yourself (gh release delete $tag --repo $RELEASE_DESKTOP_REPO --yes), then publish again." >&2
    fi
    rm -rf "$scratch"
    return 1
  fi

  # 5. Publish.
  if [[ "$FOUND_DRAFT" == true ]]; then
    edit=(release edit "$tag" --repo "$RELEASE_DESKTOP_REPO" --draft=false)
    if [[ "$RELEASE_DESKTOP_BETA" == 1 ]]; then edit+=(--latest=false); else edit+=(--latest); fi
    if ! release_desktop_gh "${edit[@]}"; then
      echo "gh could not publish the draft $tag. It holds exactly these files, checked; publish again to finish, and it is taken up as it is. Look at it: gh release view $tag --repo $RELEASE_DESKTOP_REPO" >&2
      rm -rf "$scratch"
      return 1
    fi
    echo "Published $tag."
  else
    echo "$tag was published already, with exactly these files, and is left as it is."
  fi

  # 6. The beta feed.
  feed_url="$RELEASE_DESKTOP_FEED_URL"
  if [[ "$RELEASE_DESKTOP_BETA" == 1 ]]; then
    feed_url="$RELEASE_DESKTOP_BETA_FEED_URL"
    if ! release_desktop_update_beta_feed "$scratch/latest.json" "$version"; then
      rm -rf "$scratch"
      return 1
    fi
  fi
  rm -rf "$scratch"

  # 7. What installed apps get.
  release_desktop_read_back "$feed_url" "$PREPARED_RECORD" \
    "$(release_desktop_asset_url "$version" "${PREPARED_SETUP##*/}")" "$PREPARED_SETUP" || status=1
  if [[ "$status" != 0 ]]; then return 1; fi
  echo "Release $version is live: $feed_url serves it, and its installer downloads byte for byte as it was built."
  echo "  $RELEASE_DESKTOP_BASE_URL/tag/$tag"
}

# release_desktop_verify_release <tag> <scratch folder> <file...>: release <tag> holds exactly these files,
# by name, and each, downloaded back with gh, is byte for byte the local file. A draft is read as its owner
# sees it, before anyone else can.
release_desktop_verify_release() {
  local tag="$1" scratch="$2" have want file line problems=()
  shift 2
  if ! have="$(release_desktop_gh release view "$tag" --repo "$RELEASE_DESKTOP_REPO" --json assets --jq '.assets[].name')"; then
    echo "gh could not list the files of release $tag." >&2
    return 1
  fi
  have="$(printf '%s\n' "${have//$'\r'/}" | sed '/^$/d' | LC_ALL=C sort)"
  want="$(for file in "$@"; do printf '%s\n' "${file##*/}"; done | LC_ALL=C sort)"
  if [[ "$have" != "$want" ]]; then
    echo "Release $tag must hold exactly these files:" >&2
    while IFS= read -r line; do echo "  $line" >&2; done <<< "$want"
    echo "and holds:" >&2
    while IFS= read -r line; do echo "  ${line:-(nothing)}" >&2; done <<< "$have"
    return 1
  fi
  rm -rf "$scratch/back"
  mkdir -p "$scratch/back"
  if ! release_desktop_gh release download "$tag" --repo "$RELEASE_DESKTOP_REPO" --dir "$scratch/back"; then
    echo "gh could not download the files of release $tag back." >&2
    return 1
  fi
  for file in "$@"; do
    if ! cmp -s "$scratch/back/${file##*/}" "$file"; then problems+=("${file##*/}"); fi
  done
  if [[ ${#problems[@]} -gt 0 ]]; then
    echo "Release $tag does not hold the files that were built here; these differ from dist/:" >&2
    printf '  %s\n' "${problems[@]}" >&2
    return 1
  fi
}

# release_desktop_drop_own_draft <tag>: delete the draft this run made, which nobody but the owner has seen.
# Only ever that draft: the releases are listed again, and anything but one draft of <tag> is left alone.
release_desktop_drop_own_draft() {
  local tag="$1"
  if release_desktop_list_releases; then
    release_desktop_find "$tag"
    if [[ "$FOUND_COUNT" == 0 ]]; then
      echo "No release $tag was left in $RELEASE_DESKTOP_REPO. Nothing was published." >&2
      return 0
    fi
    if [[ "$FOUND_COUNT" == 1 && "$FOUND_DRAFT" == true ]] \
      && release_desktop_gh release delete "$tag" --repo "$RELEASE_DESKTOP_REPO" --yes; then
      echo "The draft $tag this run made was deleted; nobody but you had seen it. Nothing was published." >&2
      return 0
    fi
  fi
  echo "The draft $tag this run made could not be deleted, and nothing was published. Look at it yourself: gh release view $tag --repo $RELEASE_DESKTOP_REPO" >&2
}

# release_desktop_dated_commit <tag>: make a commit for <tag> on the default branch of the releases
# repository and print its id; a release is made on it with --target. GitHub dates a release by the commit
# its tag points at, not by when it was published, and lists the releases of one date by version, a tag
# that is no version last. While every tag pointed at the repository's first commit, every release had
# that one date, and the office server's releases were listed after all of the app's, on the last page.
# The commit changes no file (the tree of the branch's head, that head its parent) and is dated now; the
# branch only moves forward to it, so a push in between refuses this. A commit made for a release that
# then fails stays on the branch, changing nothing; the next run makes another.
release_desktop_dated_commit() {
  local tag="$1" repo="repos/$RELEASE_DESKTOP_REPO" branch head tree commit
  if ! branch="$(release_desktop_gh api "$repo" --jq .default_branch)" || [[ -z "$branch" ]]; then
    echo "gh could not read the default branch of $RELEASE_DESKTOP_REPO. Nothing was uploaded." >&2
    return 1
  fi
  if ! head="$(release_desktop_gh api "$repo/commits/$branch" --jq '.sha + " " + .commit.tree.sha')"; then
    echo "gh could not read the head of $branch in $RELEASE_DESKTOP_REPO. Nothing was uploaded." >&2
    return 1
  fi
  tree="${head#* }"
  head="${head%% *}"
  if [[ ! "$head" =~ ^[0-9a-f]{40,64}$ || ! "$tree" =~ ^[0-9a-f]{40,64}$ ]]; then
    echo "GitHub named the head of $branch in $RELEASE_DESKTOP_REPO as '$head $tree', not a commit and its tree. Nothing was uploaded." >&2
    return 1
  fi
  if ! commit="$(release_desktop_gh api -X POST "$repo/git/commits" -f "message=Release $tag" -f "tree=$tree" \
    -f "parents[]=$head" --jq .sha)" || [[ ! "$commit" =~ ^[0-9a-f]{40,64}$ ]]; then
    echo "gh could not make the commit for $tag in $RELEASE_DESKTOP_REPO. Nothing was uploaded." >&2
    return 1
  fi
  if ! release_desktop_gh api -X PATCH "$repo/git/refs/heads/$branch" -f "sha=$commit" -F force=false --silent; then
    echo "gh could not move $branch of $RELEASE_DESKTOP_REPO to the commit for $tag (did something else push to it?). Nothing was uploaded; publish again." >&2
    return 1
  fi
  echo "$commit"
}

# release_desktop_update_beta_feed <latest.json> <version>: put the beta feed into the release tagged beta, a
# published prerelease that holds only it; the first beta makes it. --clobber deletes the old file before
# it uploads the new one, so for a moment the app finds no beta feed and takes the stable answer.
release_desktop_update_beta_feed() {
  local feed="$1" version="$2" tag="$RELEASE_DESKTOP_BETA_TAG"
  release_desktop_list_releases || return 1
  release_desktop_find "$tag"
  if [[ "$FOUND_COUNT" == 0 ]]; then
    if release_desktop_gh release create "$tag" --repo "$RELEASE_DESKTOP_REPO" --prerelease --latest=false \
      --title "Beta feed" \
      --notes "The update feed of the beta channel. Every beta replaces latest.json here; its installer is in the release of its version." \
      "$feed"; then
      return 0
    fi
    echo "gh could not make the release $tag with the beta feed. v$version is published; publish again to finish." >&2
    return 1
  fi
  if [[ "$FOUND_COUNT" != 1 || "$FOUND_DRAFT" != false || "$FOUND_PRERELEASE" != true ]]; then
    echo "The release tagged $tag in $RELEASE_DESKTOP_REPO must be one published prerelease, and it is $FOUND_STATE (of $FOUND_COUNT). Put it right on GitHub, then publish again: v$version is published, and the beta feed is not moved yet." >&2
    return 1
  fi
  if ! release_desktop_gh release upload "$tag" "$feed" --repo "$RELEASE_DESKTOP_REPO" --clobber; then
    echo "gh could not replace the beta feed. v$version is published; publish again to finish." >&2
    return 1
  fi
}

# release_desktop_read_back <feed url> <record> <installer url> <installer>: the public addresses serve what
# was built, downloaded as an installed app downloads them. GitHub can take a moment to serve a release
# that was just published, so it asks up to RELEASE_DESKTOP_READBACK_TRIES times,
# RELEASE_DESKTOP_READBACK_WAIT seconds apart. A release that is public is not taken back by this run: on a
# failure it says what it found, and stops.
release_desktop_read_back() {
  local feed_url="$1" record="$2" setup_url="$3" setup="$4" scratch try=1 feed_ok=0 setup_ok=0
  if ! scratch="$(mktemp -d)"; then
    echo "The release is published, but this run could not make a temp folder (check TMPDIR), so the public addresses were not read back. Look at them yourself: curl -fsSL $feed_url" >&2
    return 1
  fi
  while true; do
    if [[ "$feed_ok" == 0 ]] && release_desktop_fetch "$feed_url" "$scratch/feed" 2>"$scratch/feed.error" \
      && cmp -s "$scratch/feed" "$record"; then
      feed_ok=1
    fi
    if [[ "$setup_ok" == 0 ]] && release_desktop_fetch "$setup_url" "$scratch/setup" 2>"$scratch/setup.error" \
      && cmp -s "$scratch/setup" "$setup"; then
      setup_ok=1
    fi
    if [[ "$feed_ok" == 1 && "$setup_ok" == 1 ]] || [[ "$try" -ge "$RELEASE_DESKTOP_READBACK_TRIES" ]]; then
      break
    fi
    try=$((try + 1))
    sleep "$RELEASE_DESKTOP_READBACK_WAIT"
  done
  if [[ "$feed_ok" == 0 ]]; then
    echo "The release is published, but $feed_url does not serve dist/${record##*/} (asked $try times). Installed apps read that address." >&2
    release_desktop_read_back_found "$scratch/feed"
  fi
  if [[ "$setup_ok" == 0 ]]; then
    echo "The release is published, but $setup_url does not serve dist/${setup##*/} (asked $try times). Installed apps download the update from there." >&2
    release_desktop_read_back_found "$scratch/setup"
  fi
  rm -rf "$scratch"
  if [[ "$feed_ok" == 0 || "$setup_ok" == 0 ]]; then
    echo "This run takes nothing back. Look at it yourself: curl -fsSL $feed_url, and gh release list --repo $RELEASE_DESKTOP_REPO" >&2
    return 1
  fi
}

# release_desktop_read_back_found <download>: what a download that was not the expected file got: the
# error, or that the bytes differ.
release_desktop_read_back_found() {
  if [[ -s "$1.error" ]]; then
    sed 's/^/  /' "$1.error" >&2
  elif [[ -f "$1" ]]; then
    echo "  It serves other bytes ($(wc -c < "$1" | tr -d ' ') of them)." >&2
  fi
}
