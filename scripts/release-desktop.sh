#!/usr/bin/env bash
# release-desktop.sh - the update feed of the desktop app: the checks `desktop-build` makes of the
# updater configuration, and `release-desktop`, which stages a release in the website checkout.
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
#   <website>/public/apps/ai-bridge/latest.json                      the feed (Tauri's static format)
#   <website>/public/apps/ai-bridge/beta/latest.json                 the beta feed (--beta), same format, same key
#   <website>/public/apps/ai-bridge/<ver>/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe
#   <website>/public/apps/ai-bridge/<ver>/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe.sig
#   <website>/public/apps/ai-bridge/<ver>/ai-bridge-desktop-<ver>-source.zip   (AGPL corresponding source)
#
# `public/` is the website's publish folder, as it was for the plugin (public/plugins/ai-bridge, served
# as /plugins/ai-bridge/). Everything here is plain functions so a test can source the file and
# replace the two that run real builds (release_desktop_build, release_desktop_source_zip).
#
# Two runs, with the user's review between them
#
#   release-desktop <website> --notes <file>   PREPARE: build, then leave the new release folder and
#                                              latest.json in the website checkout, uncommitted. It also
#                                              keeps dist/release-<ver>.feed.json, a byte copy of the
#                                              latest.json it wrote (the record).
#   release-desktop <website> --publish        PUBLISH exactly what the prepare run left: no build, no
#                                              --notes. It commits that folder and pushes main.
#
# With --beta on both runs the feed that is written and checked is beta/latest.json, and the public
# latest.json is not touched: a staged change to it refuses the run. Every other check is the same one.
# A beta's folder is an ordinary <ver>/ folder, never replaced, so it reaches stable as a new version.
#
# The publish run is a different command because the prepare run leaves the website dirty, which the
# prepare run itself refuses. It trusts nothing it did not just check (release_desktop_check_staged):
# the website holds that release and nothing else, for the version of desktop/Cargo.toml, with files
# that are byte for byte what this repository's dist/ holds, a latest.json that is byte for byte the
# record, and a .sig that carries the version. Git can hide a file from `status` (assume-unchanged,
# skip-worktree) and a hook of the website can change what a commit holds, so the publish run also
# refuses hidden files, and after its commit, before the push, it reads the commit back
# (release_desktop_verify_commit) and undoes its own commit if it is not the prepared release (a
# compare-and-swap, so a commit that landed meanwhile is never lost), and what it pushes is that
# verified commit, as an object (<id>^{commit}), never whatever HEAD has become and never a bare id, which
# git would first take for a branch of that name. Afterwards it reads origin's main back and fails if
# origin holds another commit. The push goes where the fetch comes from: the preflight refuses a pushurl /
# pushInsteadOf that sends it elsewhere.
#
# The JSON of the updater configuration and of the feeds is read with node -e (node is required for
# the webview build anyway); the feed is written with Python, as before.

UPDATER_CONF_REL="desktop/src-tauri/tauri.updater.conf.json"
RELEASE_DESKTOP_SITE_DIR="public/apps/ai-bridge"
RELEASE_DESKTOP_BASE_URL="https://birkankader.com/apps/ai-bridge"
# The feed of this run, under the site folder: latest.json, or beta/latest.json with --beta.
RELEASE_DESKTOP_FEED="latest.json"
RELEASE_DESKTOP_BETA_FEED="beta/latest.json"
RELEASE_DESKTOP_ORIGINS=(
  "https://github.com/Birkankader/personel-website.git"
  "git@github.com:Birkankader/personel-website.git"
)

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
  echo "Usage: bash ./scripts/build.sh release-desktop <website-checkout> --notes <file> [--beta]   (prepare: build and stage)" >&2
  echo "       bash ./scripts/build.sh release-desktop <website-checkout> --publish [--beta]        (publish what was prepared)" >&2
}

# release_desktop_build <root>: the signed installer and its .sig, in <root>/dist.
release_desktop_build() {
  bash "$1/scripts/build.sh" desktop-build
}

# release_desktop_source_zip <root>: dist/ai-bridge-desktop-<ver>-source.zip.
release_desktop_source_zip() {
  bash "$1/scripts/build.sh" source-zip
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

# release_desktop <root> <version> <website-checkout> --notes <file>
# release_desktop <root> <version> <website-checkout> --publish
#
# The prepare run (--notes) puts a release in the website checkout, in this order. Every check that can
# refuse comes before the long build, and nothing is committed or pushed.
#   1. the website is a git checkout with no uncommitted change;
#   2. this repository has no untracked file the source zip would pick up;
#   3. a signing key and tauri.updater.conf.json exist;
#   4. desktop-build (setup + .sig);  5. source-zip; the .sig must sign version <ver>;
#   6. setup, .sig and zip are copied to <website>/public/apps/ai-bridge/<ver>/;
#   7. latest.json is written, and kept as dist/release-<ver>.feed.json (the record);
#   8. what was written is printed.
# The files stay uncommitted in the website for the user to review, and the setup, .sig, zip and record
# stay in this repository's dist/.
#
# The publish run (--publish) builds nothing and takes no --notes; see release_desktop_publish_run.
release_desktop() {
  local root="$1" version="$2"
  shift 2
  local site="" notes="" notes_given=0 publish=0
  RELEASE_DESKTOP_FEED="latest.json"
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --publish) publish=1 ;;
      --beta) RELEASE_DESKTOP_FEED="$RELEASE_DESKTOP_BETA_FEED" ;;
      --notes)
        shift
        notes="${1:-}"
        notes_given=1
        ;;
      -*) echo "Unknown option: $1" >&2; release_desktop_usage; return 1 ;;
      *)
        if [[ -n "$site" ]]; then release_desktop_usage; return 1; fi
        site="$1"
        ;;
    esac
    shift || true
  done
  if [[ -z "$site" ]]; then
    release_desktop_usage
    return 1
  fi
  if [[ "$publish" == 1 && "$notes_given" == 1 ]]; then
    echo "--notes is for the prepare run; --publish publishes what that run left, with the notes it wrote into latest.json." >&2
    release_desktop_usage
    return 1
  fi
  if [[ "$publish" == 0 && -z "$notes" ]]; then
    release_desktop_usage
    return 1
  fi
  if [[ "$publish" == 0 ]]; then
    if [[ ! -f "$notes" || -z "$(tr -d '[:space:]' < "$notes")" ]]; then
      echo "The release notes file '$notes' is missing or empty." >&2
      return 1
    fi
    notes="$(cd "$(dirname "$notes")" && pwd)/$(basename "$notes")"
  fi

  # 1. The website.
  if [[ ! -d "$site" ]] || ! site="$(cd "$site" && pwd)" || [[ ! -e "$site/.git" ]] \
    || ! git -C "$site" rev-parse --git-dir >/dev/null 2>&1; then
    echo "'$site' is not the top folder of a git checkout of the website." >&2
    return 1
  fi
  if [[ "$publish" == 1 ]]; then
    release_desktop_publish_run "$root" "$version" "$site"
    return
  fi
  if [[ -n "$(git -C "$site" status --porcelain)" ]]; then
    echo "The website checkout has uncommitted changes. Commit or stash them first:" >&2
    git -C "$site" status --short >&2
    return 1
  fi
  if [[ -e "$site/$RELEASE_DESKTOP_SITE_DIR/$version" ]]; then
    echo "Version $version is already in the website ($RELEASE_DESKTOP_SITE_DIR/$version). Raise the version in desktop/Cargo.toml (desktop-version) instead of replacing a release." >&2
    return 1
  fi

  # 2. Untracked files would end up in the corresponding source.
  local untracked
  untracked="$(git -C "$root" ls-files --others --exclude-standard)"
  if [[ -n "$untracked" ]]; then
    echo "This repository has untracked files. The source zip would include them; commit or remove them first:" >&2
    printf '%s\n' "$untracked" | head -20 >&2
    return 1
  fi

  # 3. The keys.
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

  # 4 and 5. The build outputs of an earlier run must not be mistaken for this one's.
  mkdir -p "$root/dist"
  rm -f "$root/dist/ai-bridge-desktop-$version"-windows-*-setup.exe \
    "$root/dist/ai-bridge-desktop-$version"-windows-*-setup.exe.sig \
    "$root/dist/ai-bridge-desktop-$version-source.zip" \
    "$root/dist/release-$version.feed.json"
  release_desktop_build "$root" || return 1
  release_desktop_source_zip "$root" || return 1

  local setup sig zip
  setup="$(find "$root/dist" -maxdepth 1 -name "ai-bridge-desktop-$version-windows-*-setup.exe" | head -1)"
  zip="$root/dist/ai-bridge-desktop-$version-source.zip"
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
  if [[ ! -f "$zip" ]]; then
    echo "source-zip left no ai-bridge-desktop-$version-source.zip in dist/." >&2
    return 1
  fi

  # 6. Copy.
  local platform setup_name target
  setup_name="${setup##*/}"
  platform="$(release_desktop_setup_platform "$setup_name")" || return 1
  target="$site/$RELEASE_DESKTOP_SITE_DIR/$version"
  mkdir -p "$target"
  cp "$setup" "$target/$setup_name"
  cp "$sig" "$target/$setup_name.sig"
  cp "$zip" "$target/${zip##*/}"

  # 7. The feed.
  local feed="$site/$RELEASE_DESKTOP_SITE_DIR/$RELEASE_DESKTOP_FEED"
  release_desktop_write_feed "$feed" "$version" "$notes" "$platform" \
    "$RELEASE_DESKTOP_BASE_URL/$version/$setup_name" "$target/$setup_name.sig" || return 1
  # The record: the feed exactly as it was written, kept in dist/ for the publish run to compare the
  # staged latest.json with.
  cp "$feed" "$root/dist/release-$version.feed.json" || return 1

  # 8. What was written.
  echo "Prepared release $version in $site/$RELEASE_DESKTOP_SITE_DIR:"
  echo "  $version/$setup_name"
  echo "  $version/$setup_name.sig"
  echo "  $version/${zip##*/}"
  echo "  $RELEASE_DESKTOP_FEED  ($platform -> $RELEASE_DESKTOP_BASE_URL/$version/$setup_name)"

  echo "Production has not changed. The files are in the website checkout, uncommitted. Review them, then publish exactly these files (no build, no --notes) with:"
  local publish_flags="--publish"
  if [[ "$RELEASE_DESKTOP_FEED" == "$RELEASE_DESKTOP_BETA_FEED" ]]; then publish_flags="--publish --beta"; fi
  echo "  bash ./scripts/build.sh release-desktop $site $publish_flags"
  echo "Keep this repository's dist/ as it is until then: the publish run compares the staged files with it, and latest.json with dist/release-$version.feed.json."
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

# release_desktop_publish_run <root> <version> <website>: the --publish run. In this order, and the
# first thing wrong refuses it, with the reason:
#   1. git hides no file of the release folder from status (release_desktop_check_hidden);
#   2. the website's uncommitted changes are exactly the release the prepare run left
#      (release_desktop_check_staged), for the version of desktop/Cargo.toml;
#   3. its files are byte for byte this repository's dist/ files of that version, its .sig carries the
#      version, and its latest.json is the feed the prepare run wrote (the record in dist/);
#   4. the publish preflight: origin, the one URL a push to it uses (the fetch URL), branch main, HEAD
#      level with origin/main after a fetch;
#   5. commit only the release folder, read the commit back, and push that commit to main
#      (release_desktop_publish).
release_desktop_publish_run() {
  local root="$1" version="$2" site="$3"
  release_desktop_check_hidden "$site" || return 1
  release_desktop_check_staged "$root" "$version" "$site" || return 1
  release_desktop_publish_preflight "$site" || return 1
  echo "Publishing release $version, exactly as it was prepared:"
  printf '  %s\n' "${STAGED_FILES[@]}" "$RELEASE_DESKTOP_FEED"
  release_desktop_publish "$site" "$version" "$root"
}

# release_desktop_check_hidden <website>: git can leave a file out of `status`: with the assume-unchanged
# bit (a lower-case tag in `ls-files -v`) or the skip-worktree bit (tag S, which a sparse checkout sets
# too). A changed file of an older release that is flagged so is committed by `commit --only <folder>`
# without ever showing up as a change, so nothing below could see it. Refuse while any file under
# public/apps/ai-bridge is flagged.
release_desktop_check_hidden() {
  local site="$1" listing line hidden=()
  listing="$(git -C "$site" ls-files -v -- "$RELEASE_DESKTOP_SITE_DIR")" || {
    echo "git could not list the files of $RELEASE_DESKTOP_SITE_DIR in the website." >&2
    return 1
  }
  while IFS= read -r line; do
    if [[ "${line:0:1}" =~ ^[[:lower:]S]$ ]]; then hidden+=("$line"); fi
  done <<< "$listing"
  if [[ ${#hidden[@]} -gt 0 ]]; then
    echo "Git hides files of $RELEASE_DESKTOP_SITE_DIR from status in the website (lower case: assume-unchanged, S: skip-worktree, which a sparse checkout sets too)." >&2
    echo "A changed file would be committed without showing up as a change. Refusing to publish with them:" >&2
    printf '  %s\n' "${hidden[@]}" | head -20 >&2
    echo "Clear the flags yourself (git update-index --no-assume-unchanged --no-skip-worktree <file>) or make them part of the checkout, then publish again." >&2
    return 1
  fi
}

# The files release_desktop_check_staged found in the release folder, for the caller to print.
STAGED_FILES=()

# release_desktop_check_staged <root> <version> <website>
#
# Succeeds only when the website's uncommitted changes are exactly what a prepare run for <version> left:
#   * public/apps/ai-bridge/<version>/ with its setup, its .sig and the source zip, all new;
#   * public/apps/ai-bridge/latest.json, new or changed;
#   * nothing else anywhere (another version's folder, a stray file, a deleted file, a file of the
#     folder that was edited after it was committed);
# and when
#   * <version> is the version of desktop/Cargo.toml (the caller passes that one), and the "version" of
#     latest.json is the same;
#   * the three files are byte for byte (cmp) the files of <root>/dist, which is what this repository
#     built, so what goes live is what was built here and reviewed there;
#   * the .sig carries version:<version> in its signed comment;
#   * latest.json lists this installer's platform and no other, with the url and signature the prepare
#     run would write for it, and is byte for byte the record <root>/dist/release-<version>.feed.json.
release_desktop_check_staged() {
  local root="$1" version="$2" site="$3"
  local folder="$RELEASE_DESKTOP_SITE_DIR/$version" feed="$RELEASE_DESKTOP_SITE_DIR/$RELEASE_DESKTOP_FEED"
  local entry code path name feed_seen=0 files=() unexpected=() other_versions=() committed_changes=()
  # The two-letter codes of `git status --porcelain`: a new file is untracked or added (and maybe
  # edited since); the feed may also be a tracked file that changed.
  local new_codes='^(\?\?|A[ M])$' feed_codes='^(\?\?|A[ M]|[ M]M|M )$'
  STAGED_FILES=()
  # -z: paths are not quoted or escaped. --untracked-files=all: every new file, not just its folder.
  while IFS= read -r -d '' entry; do
    code="${entry:0:2}"
    path="${entry:3}"
    if [[ "$path" == "$feed" && "$code" =~ $feed_codes ]]; then
      feed_seen=1
    elif [[ "$path" == "$folder/"* && "${path#"$folder"/}" != */* && "$code" =~ $new_codes ]]; then
      files+=("${path#"$folder"/}")
    elif [[ "$path" == "$RELEASE_DESKTOP_SITE_DIR/$RELEASE_DESKTOP_BETA_FEED" ]]; then
      # Only a stable run gets here: a beta run took it as its feed above.
      echo "The website has a staged beta feed ($path). A stable publish never carries it: publish it with --publish --beta, or remove it yourself." >&2
      return 1
    elif [[ "$path" == "$RELEASE_DESKTOP_SITE_DIR/"*/* && "$path" != "$folder/"* ]]; then
      name="${path#"$RELEASE_DESKTOP_SITE_DIR"/}"
      # A folder that HEAD already holds is a release that was published (a file of it was deleted,
      # changed or added to); one it does not hold is a release that was prepared and not published.
      if [[ -n "$(git -C "$site" ls-tree --name-only HEAD -- "$RELEASE_DESKTOP_SITE_DIR/${name%%/*}/")" ]]; then
        committed_changes+=("$code $path")
      else
        other_versions+=("${name%%/*}")
      fi
      unexpected+=("$code $path")
    else
      unexpected+=("$code $path")
    fi
  done < <(git -C "$site" status --porcelain=v1 -z --untracked-files=all)

  if [[ ${#other_versions[@]} -gt 0 ]]; then
    echo "The website holds an unpublished release of $(printf '%s\n' "${other_versions[@]}" | sort -u | paste -sd' ' -), but desktop/Cargo.toml says $version." >&2
    echo "Prepare the release again for $version (after removing the staged files from the website yourself), or put the version back." >&2
    return 1
  fi
  if [[ ${#committed_changes[@]} -gt 0 ]]; then
    echo "The website changes files of a release that is already committed (a release that was published is never edited, added to or removed):" >&2
    printf '  %s\n' "${committed_changes[@]}" | head -20 >&2
    echo "Put them back as they are committed (git restore), then publish again." >&2
    return 1
  fi
  if [[ ${#unexpected[@]} -gt 0 ]]; then
    echo "The website has uncommitted changes that are not the prepared release. Refusing to publish anything with them:" >&2
    printf '  %s\n' "${unexpected[@]}" | head -20 >&2
    return 1
  fi
  if [[ ${#files[@]} -eq 0 && "$feed_seen" == 0 ]]; then
    echo "Nothing is prepared in the website: no $folder/ and no changed latest.json." >&2
    echo "Run the prepare step first: bash ./scripts/build.sh release-desktop <website-checkout> --notes <file>" >&2
    return 1
  fi

  # Exactly the three files of this version, in a folder that is all new.
  local setup="" expected=() found
  for name in "${files[@]}"; do
    if [[ "$name" == "ai-bridge-desktop-$version-windows-"*"-setup.exe" ]]; then setup="$name"; fi
  done
  if [[ -z "$setup" ]]; then
    echo "$folder/ has no ai-bridge-desktop-$version-windows-<arch>-setup.exe among the new files." >&2
    return 1
  fi
  expected=("$setup" "$setup.sig" "ai-bridge-desktop-$version-source.zip")
  found="$(printf '%s\n' "${files[@]}" | sort)"
  if [[ "$found" != "$(printf '%s\n' "${expected[@]}" | sort)" ]]; then
    echo "$folder/ must hold exactly these new files, and holds:" >&2
    printf '  %s\n' "${files[@]}" >&2
    printf 'expected:\n  %s\n' "${expected[@]}" >&2
    return 1
  fi
  if [[ "$feed_seen" == 0 ]]; then
    echo "$feed is not new or changed: the prepare run writes it, and it is what tells installed apps about $version." >&2
    return 1
  fi

  # What goes live is what this repository built.
  for name in "${expected[@]}"; do
    if [[ ! -f "$root/dist/$name" ]]; then
      echo "dist/$name does not exist in this repository, so the staged file cannot be checked against what was built here." >&2
      echo "The prepare run leaves it there; do not clear dist/ between the two runs." >&2
      return 1
    fi
    if ! cmp -s "$site/$folder/$name" "$root/dist/$name"; then
      echo "$folder/$name is not the file this repository built (dist/$name differs)." >&2
      echo "Refusing to publish a file that was not built here. Prepare the release again." >&2
      return 1
    fi
  done

  # The signature is for this version: every installed app checks the version inside it.
  release_desktop_sig_check "$root/dist/$setup.sig" "$version" || return 1

  # latest.json is the feed the prepare run wrote: this version, this installer's platform and no
  # other, the url and the signature the prepare run derives from the installer's name and the .sig.
  # Only the notes and the date are not derived, so the record (a byte copy of what the prepare run
  # wrote) must also be there and equal.
  local record="$root/dist/release-$version.feed.json" record_name="dist/release-$version.feed.json"
  local platform url
  platform="$(release_desktop_setup_platform "$setup")" || return 1
  url="$RELEASE_DESKTOP_BASE_URL/$version/$setup"
  release_desktop_feed_has_problem "$site/$feed" "$version" "$platform" "$url" "$root/dist/$setup.sig" \
    && { echo "$feed $FEED_PROBLEM." >&2
         echo "Refusing to publish a feed that was edited after the prepare run, or is not this release's. Prepare the release again." >&2
         return 1; }
  if [[ ! -f "$record" ]]; then
    echo "$record_name does not exist: the prepare run keeps there the latest.json it wrote, and the staged $feed is checked against it." >&2
    echo "Do not clear dist/ between the two runs. Prepare the release again." >&2
    return 1
  fi
  release_desktop_feed_has_problem "$record" "$version" "$platform" "$url" "$root/dist/$setup.sig" \
    && { echo "$record_name, the record of the feed the prepare run wrote, $FEED_PROBLEM." >&2
         echo "Refusing to publish. Prepare the release again." >&2
         return 1; }
  if ! cmp -s "$site/$feed" "$record"; then
    echo "$feed is not the file the prepare run wrote: it differs from $record_name." >&2
    echo "Refusing to publish a feed that was edited after the prepare run (its notes, its date or anything else). Prepare the release again." >&2
    return 1
  fi
  STAGED_FILES=("$version/${expected[0]}" "$version/${expected[1]}" "$version/${expected[2]}")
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
    3) FEED_PROBLEM="says version $out, but the release folder and desktop/Cargo.toml say $2" ;;
    1) FEED_PROBLEM="is not the feed a prepare run writes for this release: $out" ;;
    *) FEED_PROBLEM="cannot be checked: $out" ;;
  esac
  return 0
}

# The publish run's last check, made after the staged files are known to be the right ones: the old
# release-site's rules. The website's main branch is what Netlify builds, so it is published from
# main, level with origin, and the origin must be the website repository. The origin is checked where
# the push goes, not only where the fetch comes from: `git remote get-url --push --all origin` is the
# list of URLs `git push origin` will use, with remote.origin.pushurl and url.<base>.pushInsteadOf
# applied, and it must be exactly one URL, the fetch URL.
release_desktop_publish_preflight() {
  local site="$1" remote ok=0 candidate push_urls push_count
  remote="$(git -C "$site" remote get-url origin 2>/dev/null || true)"
  for candidate in "${RELEASE_DESKTOP_ORIGINS[@]}"; do
    [[ "$remote" == "$candidate" ]] && ok=1
  done
  if [[ "$ok" != 1 ]]; then
    echo "The website's origin must be Birkankader/personel-website (it is '${remote:-none}')." >&2
    return 1
  fi
  if ! push_urls="$(git -C "$site" remote get-url --push --all origin 2>/dev/null)"; then
    echo "git could not tell where a push to the website's origin goes (git remote get-url --push --all origin)." >&2
    return 1
  fi
  push_urls="${push_urls//$'\r'/}"
  push_count="$(printf '%s\n' "$push_urls" | grep -c . || true)"
  if [[ "$push_count" -ne 1 ]]; then
    echo "A push to the website's origin goes to $push_count URLs (git remote get-url --push --all origin), and a release goes to exactly one:" >&2
    printf '  %s\n' "$push_urls" >&2
    echo "Remove the extra remote.origin.url / remote.origin.pushurl entries, then publish again." >&2
    return 1
  fi
  if [[ "$push_urls" != "$remote" ]]; then
    echo "A push to the website's origin goes to '$push_urls', not to the origin that was checked, '$remote'." >&2
    echo "Something redirects the push: remote.origin.pushurl, or a url.<base>.pushInsteadOf rule. Remove it, then publish again." >&2
    return 1
  fi
  if [[ "$(git -C "$site" branch --show-current)" != main ]]; then
    echo "Publish from the website's main branch." >&2
    return 1
  fi
  git -C "$site" fetch origin main || return 1
  if [[ "$(git -C "$site" rev-parse HEAD)" != "$(git -C "$site" rev-parse origin/main)" ]]; then
    echo "The website checkout must match origin/main before publishing. Sync it first." >&2
    return 1
  fi
}

# release_desktop_publish <website> <version> <root>: commit the release folder, and only it, read the
# commit back, and push exactly the commit that was read back.
# --sparse: a checkout that leaves the folder out of its sparse checkout would otherwise refuse
# to stage the new files.
# The website's hooks run as they always do (nothing here skips them); what they, or a change made
# since the checks, did to the commit is what release_desktop_verify_commit looks at.
# The push names the commit as an object, <id>^{commit}:refs/heads/main, never HEAD and never the bare id.
# For the source side of a refspec `git push` matches ref NAMES before it tries an object id, so
# <id>:refs/heads/main would push a branch named like the id (a hook of the website, or another process,
# can make one, pointing at any commit) while rev-parse, cat-file and update-ref took the id for the
# commit; <id>^{commit} is an object expression and cannot be a ref name. So a process that amends or moves
# HEAD, or makes a ref named like the commit, after the read-back cannot make origin receive anything but
# the commit that was checked. And the claim is checked after the push, not assumed: origin's main is read
# back (git ls-remote) and must be that commit. A push to a remote cannot be undone, so when origin holds
# another commit (a hook of the origin, or a second push in between) the run says so, names both commits
# and fails, and does nothing else.
release_desktop_publish() {
  local site="$1" version="$2" root="$3" parent commit current remote_main="" id ref read_status
  git -C "$site" add --sparse -- "$RELEASE_DESKTOP_SITE_DIR" || return 1
  if git -C "$site" diff --cached --quiet -- "$RELEASE_DESKTOP_SITE_DIR"; then
    echo "Release files already match; nothing to publish."
    return 0
  fi
  parent="$(git -C "$site" rev-parse HEAD)" || return 1
  git -C "$site" commit --only -m "AI Bridge desktop $version" -- "$RELEASE_DESKTOP_SITE_DIR" || return 1
  release_desktop_verify_commit "$root" "$site" "$version" "$parent" || return 1
  commit="$VERIFIED_COMMIT"
  if [[ ! "$commit" =~ ^[0-9a-f]{40,64}$ ]]; then
    echo "No verified commit to push; nothing was pushed." >&2
    return 1
  fi
  git -C "$site" push origin "$commit^{commit}:refs/heads/main" || return 1
  read_status=0
  release_desktop_git_read "$site" ls-remote origin refs/heads/main || read_status=$?
  if [[ "$read_status" -ne 0 ]]; then
    if [[ "$read_status" == "$RELEASE_DESKTOP_NO_SCRATCH" ]]; then
      echo "The push of commit $commit went through, but this run could not make a temp file: check TMPDIR. So origin's main was not read back, and it is not known what origin holds." >&2
    else
      echo "The push of commit $commit went through, but git could not read origin's main back (git ls-remote origin refs/heads/main), so it is not known what origin holds. git said:" >&2
      printf '%s\n' "$GIT_READ_ERROR" | sed 's/^/  /' >&2
    fi
    echo "A push to a remote cannot be undone. Look at it yourself: git -C $site ls-remote origin refs/heads/main" >&2
    return 1
  fi
  while read -r id ref; do
    [[ "$ref" == refs/heads/main ]] && remote_main="$id"
  done <<< "$GIT_READ_OUT"
  if [[ "$remote_main" != "$commit" ]]; then
    echo "origin holds another commit. This run pushed the verified commit $commit, but origin's main is ${remote_main:-not listed by git ls-remote at all}." >&2
    echo "A push to a remote cannot be undone, and this run does nothing more. Do not announce the release before you know what the website builds: git -C $site ls-remote origin refs/heads/main" >&2
    return 1
  fi
  echo "Pushed the release files (commit $commit), and origin's main is that commit. The website's own build publishes them; check its deploy before announcing the release."
  current="$(git -C "$site" rev-parse HEAD 2>/dev/null || true)"
  if [[ "$current" != "$commit" ]]; then
    echo "Note: the website's HEAD is ${current:-unknown}, not the commit that was pushed. Something moved it after the read-back; origin received only the commit that was checked. Look at it yourself: git -C $site log --oneline -5" >&2
  fi
}

# release_desktop_git_read <website> <git args...>: run `git -C <website> <args>` and keep its two streams
# apart, so that a failure can be reported with git's own words. GIT_READ_OUT is what it printed (no trailing
# newlines, no carriage returns) and GIT_READ_ERROR what it said on stderr (on a failure that said nothing,
# "(git printed nothing)"); the status is git's. When not even a scratch folder can be made, git is not run at
# all: the status is RELEASE_DESKTOP_NO_SCRATCH, which no run of git ends with, and GIT_READ_ERROR says so. The
# callers tell that from a git that failed, and say "could not make a temp file: check TMPDIR" rather than
# blame git. On success git's stderr, if any, is passed on to ours: a warning is not hidden.
# 75 is sysexits' EX_TEMPFAIL ("temporary failure"); git exits with 0, 1, 128, 129 and the like, never 75.
RELEASE_DESKTOP_NO_SCRATCH=75
GIT_READ_OUT=""
GIT_READ_ERROR=""
release_desktop_git_read() {
  local site="$1" scratch status=0
  shift
  GIT_READ_OUT=""
  GIT_READ_ERROR=""
  if ! scratch="$(mktemp -d)"; then
    GIT_READ_ERROR="mktemp could not make a folder to read git's answer into"
    return "$RELEASE_DESKTOP_NO_SCRATCH"
  fi
  git -C "$site" "$@" > "$scratch/out" 2> "$scratch/error" || status=$?
  GIT_READ_OUT="$(tr -d '\r' < "$scratch/out")"
  GIT_READ_ERROR="$(tr -d '\r' < "$scratch/error")"
  rm -rf "$scratch"
  if [[ "$status" -ne 0 ]]; then
    [[ -n "$GIT_READ_ERROR" ]] || GIT_READ_ERROR="(git printed nothing)"
  elif [[ -n "$GIT_READ_ERROR" ]]; then
    printf '%s\n' "$GIT_READ_ERROR" >&2
  fi
  return "$status"
}

# The commit release_desktop_verify_commit read back and found to be the prepared release, '' until then.
VERIFIED_COMMIT=""

# release_desktop_committed_file_matches <website> <commit> <path> <file>: is <path>, as <commit> holds it,
# byte for byte <file>? 0: yes. 1: no, it differs. 2: git could not read it, and COMMITTED_READ_ERROR is what
# git said (a missing path in the commit included: git does not tell that from a repository it cannot read).
# RELEASE_DESKTOP_NO_SCRATCH: not even a scratch folder could be made, so git was not asked (COMMITTED_READ_ERROR
# says so): it is the temp folder that failed, not git.
# The blob is read with `git cat-file blob <commit>:<path>`, never `git show <commit>:<path>`: show first
# checks whether its argument could be a file name, and on Windows that stat of "<40 hex digits>:<path>" under
# the checkout is refused as "Filename too long" when the checkout's own path is more than about 140
# characters (the 40-digit id and the path in the website come on top of it, against the 260 of MAX_PATH).
# git's output goes to a file, not through a pipe into cmp: cmp stops at the first byte that differs, and
# a git that gets a broken pipe would then look like a git that failed.
COMMITTED_READ_ERROR=""
release_desktop_committed_file_matches() {
  local site="$1" commit="$2" path="$3" file="$4" scratch status=0
  COMMITTED_READ_ERROR=""
  if ! scratch="$(mktemp -d)"; then
    COMMITTED_READ_ERROR="mktemp could not make a folder to read the file into"
    return "$RELEASE_DESKTOP_NO_SCRATCH"
  fi
  if ! git -C "$site" cat-file blob "$commit:$path" > "$scratch/blob" 2> "$scratch/error"; then
    COMMITTED_READ_ERROR="$(tr -d '\r' < "$scratch/error")"
    [[ -n "$COMMITTED_READ_ERROR" ]] || COMMITTED_READ_ERROR="(git printed nothing)"
    status=2
  elif ! cmp -s "$scratch/blob" "$file"; then
    status=1
  fi
  rm -rf "$scratch"
  return "$status"
}

# release_desktop_verify_commit <root> <website> <version> <parent>: the commit just made (HEAD, on top of
# <parent>) is the prepared release and nothing else, before anything is pushed. The id of HEAD is read
# once; every later read names that id (never HEAD, which another process may move), and on success the
# id is in VERIFIED_COMMIT, for the push to use:
#   * `git diff --name-status <parent> <commit>` lists exactly the three new files of the release folder
#     (A) and latest.json (A or M);
#   * each of those files, as the commit holds it (`git cat-file blob <commit>:<path>`, see
#     release_desktop_committed_file_matches), is byte for byte the file of <root>/dist, and latest.json is
#     byte for byte the record dist/release-<version>.feed.json.
# This is what the checks made before the commit cannot see: a pre-commit hook of the website that
# swaps a file or adds one, a flag git keeps out of status, a link in place of a file. On any mismatch
# it undoes only the commit this run made, says what differed, and fails. When git itself cannot read a
# file back, or cannot list what the commit changes (`git diff`), it does the same, but says that, with git's
# own words (a read that fails is not a file that differs), and a rev:path argument is only ever given to
# `cat-file`. The undo is a compare-and-swap,
# `git update-ref HEAD <parent> <commit>`: HEAD moves back to <parent> only if it is still <commit>, and
# like a soft reset it leaves the index and the work tree alone (the files stay staged). If HEAD is not
# <commit> any more (a commit landed since the check), the swap fails, the user's commit stays where it
# is, and the message says the undo did not happen. If HEAD is not exactly one commit on top of <parent>
# to begin with it undoes nothing: the commits are not all this run's. That is also what happens when
# `git rev-list`, the command that shows it, fails: nothing has been proved about HEAD, so nothing is undone,
# and the message is git's own words, not a hook blamed for a git failure. Nor is git blamed when it was never
# asked: a read that could not even make a scratch folder (TMPDIR names a folder that is not there, or a full
# disk) says "could not make a temp file: check TMPDIR" (RELEASE_DESKTOP_NO_SCRATCH); the commit is undone or
# kept exactly as for a read that git failed, since what is known about it is the same.
release_desktop_verify_commit() {
  local root="$1" site="$2" version="$3" parent="$4"
  local feed="$RELEASE_DESKTOP_SITE_DIR/$RELEASE_DESKTOP_FEED" record="dist/release-$version.feed.json"
  local commit listing line rel have="" want="" feed_listed=0 problems=() unreadable=() status listing_error="" listing_status=0
  local no_scratch=() read_status listing_no_scratch=0
  VERIFIED_COMMIT=""
  commit="$(git -C "$site" rev-parse HEAD)" || return 1
  read_status=0
  release_desktop_git_read "$site" rev-list --parents -n 1 "$commit" -- || read_status=$?
  if [[ "$read_status" -ne 0 ]]; then
    if [[ "$read_status" == "$RELEASE_DESKTOP_NO_SCRATCH" ]]; then
      echo "This run could not make a temp file: check TMPDIR. So git was not asked to read the website's history (git rev-list --parents -n 1 $commit), and the commit this run made cannot be checked. Nothing was pushed, and nothing was undone." >&2
      echo "Fix the temp folder, then look at the website yourself: git -C $site log --oneline -5" >&2
    else
      echo "git could not read the website's history (git rev-list --parents -n 1 $commit), so the commit this run made cannot be checked. Nothing was pushed, and nothing was undone. git said:" >&2
      printf '%s\n' "$GIT_READ_ERROR" | sed 's/^/  /' >&2
      echo "That is git failing, not a git hook. Look at it yourself: git -C $site log --oneline -5" >&2
    fi
    return 1
  fi
  if [[ "$GIT_READ_OUT" != "$commit $parent" ]]; then
    echo "The website's HEAD is not the one commit this run made on top of $parent (a git hook made more commits, or none was made). Nothing was pushed, and nothing was undone." >&2
    echo "Look at it yourself: git -C $site log --oneline -5" >&2
    return 1
  fi

  # HEAD is proved to be exactly one commit on <parent> from here on, so a failure below can be undone.
  if release_desktop_git_read "$site" diff --name-status --no-renames "$parent" "$commit" --; then
    listing="$GIT_READ_OUT"
    while IFS= read -r line; do
      [[ -n "$line" ]] || continue
      if [[ "$line" == "A"$'\t'"$feed" || "$line" == "M"$'\t'"$feed" ]]; then
        feed_listed=1
      else
        have+="$line"$'\n'
      fi
    done <<< "$listing"
    for rel in "${STAGED_FILES[@]}"; do
      want+="A"$'\t'"$RELEASE_DESKTOP_SITE_DIR/$rel"$'\n'
    done
    if [[ "$feed_listed" != 1 || "$(printf '%s' "$have" | LC_ALL=C sort)" != "$(printf '%s' "$want" | LC_ALL=C sort)" ]]; then
      problems+=("the commit must add the three files of $RELEASE_DESKTOP_SITE_DIR/$version/ and add or change $feed, and nothing else; it changes:")
      while IFS= read -r line; do
        [[ -n "$line" ]] && problems+=("    $line")
      done <<< "$listing"
    fi
  else
    listing_status=$?
    listing_error="$GIT_READ_ERROR"
  fi
  for rel in "${STAGED_FILES[@]}"; do
    status=0
    release_desktop_committed_file_matches "$site" "$commit" "$RELEASE_DESKTOP_SITE_DIR/$rel" "$root/dist/${rel#*/}" || status=$?
    case "$status" in
      0) ;;
      1) problems+=("$RELEASE_DESKTOP_SITE_DIR/$rel, as committed, is not dist/${rel#*/}") ;;
      "$RELEASE_DESKTOP_NO_SCRATCH") no_scratch+=("$RELEASE_DESKTOP_SITE_DIR/$rel") ;;
      *) unreadable+=("$RELEASE_DESKTOP_SITE_DIR/$rel: $COMMITTED_READ_ERROR") ;;
    esac
  done
  status=0
  release_desktop_committed_file_matches "$site" "$commit" "$feed" "$root/$record" || status=$?
  case "$status" in
    0) ;;
    1) problems+=("$feed, as committed, is not $record") ;;
    "$RELEASE_DESKTOP_NO_SCRATCH") no_scratch+=("$feed") ;;
    *) unreadable+=("$feed: $COMMITTED_READ_ERROR") ;;
  esac
  # A listing that git failed to give, and one that could not be asked for (no scratch folder), are told apart.
  if [[ -n "$listing_error" && "$listing_status" == "$RELEASE_DESKTOP_NO_SCRATCH" ]]; then
    listing_no_scratch=1
  fi

  if [[ ${#problems[@]} -gt 0 || ${#unreadable[@]} -gt 0 || ${#no_scratch[@]} -gt 0 || -n "$listing_error" ]]; then
    if [[ ${#problems[@]} -gt 0 ]]; then
      echo "The commit this run made is not the release that was prepared. Nothing was pushed:" >&2
      printf '  %s\n' "${problems[@]}" >&2
    fi
    if [[ "$listing_no_scratch" == 1 ]]; then
      echo "This run could not make a temp file: check TMPDIR. So git was not asked what the commit this run made changes (git diff --name-status $parent $commit), and the commit cannot be checked. Nothing was pushed." >&2
    elif [[ -n "$listing_error" ]]; then
      echo "git could not list what the commit this run made changes (git diff --name-status $parent $commit), so the commit cannot be checked. Nothing was pushed. git said:" >&2
      printf '%s\n' "$listing_error" | sed 's/^/  /' >&2
    fi
    if [[ ${#no_scratch[@]} -gt 0 ]]; then
      echo "This run could not make a temp file: check TMPDIR. So git was not asked to read ${#no_scratch[@]} file(s) back from the commit this run made, and the commit cannot be checked. Nothing was pushed:" >&2
      printf '  %s\n' "${no_scratch[@]}" >&2
    fi
    if [[ ${#unreadable[@]} -gt 0 ]]; then
      echo "git could not read ${#unreadable[@]} file(s) back from the commit this run made, so the commit cannot be checked. Nothing was pushed. git said:" >&2
      printf '  %s\n' "${unreadable[@]}" >&2
    fi
    if git -C "$site" update-ref -m "release-desktop: undo $version" HEAD "$parent" "$commit"; then
      echo "That commit was undone (git update-ref HEAD $parent $commit); its files are staged in the website again." >&2
      if [[ ${#problems[@]} -gt 0 ]]; then
        echo "A git hook of the website, or a change made while this ran, is the likely cause." >&2
      else
        if [[ ${#unreadable[@]} -gt 0 || ( -n "$listing_error" && "$listing_no_scratch" != 1 ) ]]; then
          echo "That is git failing, not a file that differs. Fix what git reported, then publish again." >&2
        fi
        if [[ ${#no_scratch[@]} -gt 0 || "$listing_no_scratch" == 1 ]]; then
          echo "That is the temp folder failing, not a file that differs. Fix TMPDIR, then publish again." >&2
        fi
      fi
    else
      echo "The undo did not happen: HEAD is not $commit any more (something moved it after this run's commit; a commit of yours, a hook or another git process), or git could not lock it. Nothing else was changed." >&2
      echo "The commit this run made is $commit, and it is still in the website's history. Look at it yourself: git -C $site log --oneline -5" >&2
      if [[ ${#problems[@]} -gt 0 ]]; then
        echo "A git hook of the website, or a change made while this ran, is the likely cause." >&2
      fi
    fi
    return 1
  fi
  VERIFIED_COMMIT="$commit"
}
