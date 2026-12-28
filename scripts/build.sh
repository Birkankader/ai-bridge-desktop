#!/usr/bin/env bash
# build.sh - unified build script
# Usage: bash ./scripts/build.sh <command>
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# Python 3 lookup (python3, python, py -3) for source-zip.
# shellcheck source=scripts/resolve-python.sh
source "$ROOT/scripts/resolve-python.sh"
# The updater configuration checks and release-desktop (functions only; nothing runs on source).
# shellcheck source=scripts/release-desktop.sh
source "$ROOT/scripts/release-desktop.sh"
# office-server-release, which uses release-desktop's GitHub helpers (functions only, likewise).
# shellcheck source=scripts/release-office-server.sh
source "$ROOT/scripts/release-office-server.sh"

# ─── Build environment resolution (single decision point) ───────────────────
# Maps each build command to a build environment, which selects which root .env
# file the webview (vite) and the desktop build load:
#
#   production   → desktop-build            (.env.production)
#   development  → everything else         (.env.development)
#
# An explicit BUILD_ENV in the caller's environment always wins, so a developer
# can force any environment for any command (e.g. BUILD_ENV=production desktop-dev).
resolve_build_env() {
  local command_name="$1"
  if [[ -n "${BUILD_ENV:-}" ]]; then
    echo "$BUILD_ENV"
    return
  fi
  case "$command_name" in
    desktop-build) echo "production" ;;
    *)             echo "development" ;;
  esac
}

# BUILD_ENV doubles as vite's mode (vite.config.ts reads process.env.BUILD_ENV).
BUILD_ENV="$(resolve_build_env "${1:-}")"
export BUILD_ENV

# ─── Build-time .env loading ────────────────────────────────────────────────
# The root .env is the single source of build-time env. We load the resolved
# environment's file (then plain .env as a fallback) and export its keys into the
# environment, so the webview (vite) and the Rust build receive them through
# process.env — the single channel. The webview (vite) filters by its own prefix
# (VITE_/AI_BRIDGE_PUBLIC_); everything else reaches only the processes started here.

# Load a single .env file: export each KEY=VALUE line (skipping comments/blanks).
# The first file to define a key wins, so an ambient or environment-specific value
# is never clobbered by the plain .env fallback.
load_env_file() {
  local file="$1"
  [[ -f "$file" ]] || return 0
  while IFS= read -r raw || [[ -n "$raw" ]]; do
    raw="${raw%$'\r'}"
    # Strip leading whitespace and an optional leading `export `.
    local line="${raw#"${raw%%[![:space:]]*}"}"
    line="${line#export }"
    # Skip blanks and comments.
    [[ -z "$line" || "$line" == \#* ]] && continue
    # Must look like KEY=VALUE.
    [[ "$line" == *=* ]] || continue
    local key="${line%%=*}"
    local val="${line#*=}"
    # Trim trailing whitespace from key; strip surrounding quotes from value.
    key="${key%"${key##*[![:space:]]}"}"
    val="${val%\"}"; val="${val#\"}"
    val="${val%\'}"; val="${val#\'}"
    if [[ -z "${!key:-}" ]]; then
      export "$key=$val"
    fi
  done < "$file"
}

# Load environment-specific file first, then plain .env as a fallback for keys
# the specific file did not define. (load_env_file never clobbers existing keys.)
load_build_env() {
  load_env_file "$ROOT/.env.$BUILD_ENV"
  load_env_file "$ROOT/.env"
}
load_build_env

# ─── The organization a build is made for ───────────────────────────────────
# desktop/organization/ (git-ignored; AGENTS.md "Organization builds") holds what a build made for
# one organization carries: organization.env, its AI_BRIDGE_ORG_* values, loaded like a .env file,
# and agents/, its own agents, which the core's build.rs compiles in (AI_BRIDGE_ORG_AGENTS, relative
# to the repository root). Without the folder the build carries no organization.
#
# AI_BRIDGE_ORGANIZATION=none makes a build that carries none although the folder is there: what
# release-desktop publishes for everyone. The values a build.sh above this one, or a .env file, already
# put into the environment go too.
if [[ "${AI_BRIDGE_ORGANIZATION:-}" == none ]]; then
  for org_name in "${!AI_BRIDGE_ORG_@}"; do unset "$org_name"; done
else
  load_env_file "$ROOT/desktop/organization/organization.env"
  if [[ -d "$ROOT/desktop/organization/agents" && -z "${AI_BRIDGE_ORG_AGENTS:-}" ]]; then
    export AI_BRIDGE_ORG_AGENTS="desktop/organization/agents"
  fi
fi

usage() {
  cat <<'HELP'
Usage: bash ./scripts/build.sh <command>

WebView (webview/, the UI):
  wv-install     pnpm install
  wv-update-browserslist Refresh the caniuse-lite (browserslist) DB in the lockfile
  wv-build       pnpm build
  wv-lint        pnpm lint: tsc, then ESLint
  wv-tsc         tsc
  wv-dev         pnpm dev (the Vite dev server)
  wv-test        pnpm test (extra args go to vitest, e.g. a path filter)
  wv-test-watch  pnpm test:watch
  wv-test-cov    pnpm test:coverage (coverage report)
  wv-test-ui     pnpm test:ui (browser dashboard)
  wv-bench-stream Replay 100/1000/10000-entry streaming fixtures

Desktop (Tauri app, desktop/; Rust backend, UI from webview/):
  desktop-dev    Vite dev server (webview/) in the background + `tauri dev`; extra args go to tauri
  desktop-build  wv-build + helper program + `tauri build` -> dist/ai-bridge-desktop-<ver>-<os>-<arch>-setup.exe
                   (Windows NSIS installer; needs Rust 1.88+ MSVC; first build is slow)
                   The helper (ai-bridge-agent-tools) is built in release and bundled as a Tauri
                   sidecar through desktop/src-tauri/tauri.bundle.conf.json, and its `aib` launcher
                   as the install folder's bin/aib.exe (Settings puts that folder on PATH).
                   Updates: when desktop/src-tauri/tauri.updater.conf.json exists (the public key and
                   the feed; make it from tauri.updater.conf.json.example) it is merged in, and the
                   app checks that feed. Without the file the build has no update feed. With the file
                   and TAURI_SIGNING_PRIVATE_KEY (the key text or the path of its file; and
                   TAURI_SIGNING_PRIVATE_KEY_PASSWORD) set, the installer is also signed:
                   dist/...-setup.exe.sig. The key is read from the environment only.
  plugin-pack    Fill desktop/src-tauri/plugin-pack with the runtime files of the default plugin pack
                   (Context Mode, Playwright CLI, ast-grep, uv) at the exact versions of
                   scripts/plugin-pack/package-lock.json and scripts/plugin-pack.sh; needs npm, curl
                   and Python 3. desktop-build runs it; run it once for desktop-dev
  desktop-test   cargo test --workspace + cargo clippy --all-targets -D warnings (extra args go to cargo test)
  desktop-lint   cargo fmt --check + cargo clippy --all-targets -D warnings
  desktop-format Format Rust workspace sources with cargo fmt
  desktop-clean  cargo clean -p for the workspace's own crates: their outputs in desktop/target, of
                   every version and incremental included; the dependencies stay. Extra args go to
                   cargo clean (--dry-run). CI runs it after restoring its cache
  desktop-version
                 Write the app version, `[workspace.package] version` in desktop/Cargo.toml, into
                   desktop/package.json and webview/package.json; --check only compares (the other
                   desktop-* commands run that check)

Source and release:
  source-zip [<zip>]
                 Package the corresponding source of the desktop app (AGPL) as
                   dist/ai-bridge-desktop-<ver>-source.zip, or as <zip> (Python 3: python3, python or
                   py -3), then run source-zip-check on it; a zip that fails is deleted
  source-zip-check <zip>
                 Check that <zip> holds exactly the files source-zip packs from this checkout (the
                   same git ls-files list: none missing, and no file entry that is not in it;
                   directory entries do not count), that the scripts its build.sh sources or runs
                   and the ones script-test runs are among them, and that `bash ./scripts/build.sh -h`
                   runs from it, unpacked into a temporary folder. An archive that fails is deleted:
                   the check names what is missing or extra and exits 1. No installs, a few seconds.
  release-desktop --notes <file>
                 PREPARE: build the signed installer for no organization, and write the link to its
                   source (the commit it is built from) into dist/ai-bridge-desktop-<ver>-source.txt
                   and the update feed into dist/release-<ver>.feed.json, for you to review. Uploads
                   nothing. Refuses on changes here that are not committed, when that commit is not on
                   the public main of github.com/Birkankader/ai-bridge-desktop, without
                   TAURI_SIGNING_PRIVATE_KEY and tauri.updater.conf.json, when
                   github.com/Birkankader/ai-bridge-releases is missing, not public or empty, already
                   has a release v<ver> or a newer one (all before the build), when the built .sig does
                   not carry the version (version:<ver> in its signed comment), and when a built program
                   names what desktop/organization/ holds. Needs gh, logged in as the owner.
  release-desktop --notes <file> --beta
  release-desktop --publish --beta
                 The same two runs for a beta: the record is dist/release-<ver>.beta.feed.json, the
                   release is a prerelease, and the feed that moves is the latest.json of the release
                   tagged beta; the public feed stays as it is.
  release-desktop --publish
                 PUBLISH exactly what the prepare run left in dist/: no build, no --notes. Refuses
                   unless dist/ holds one installer of the version of desktop/Cargo.toml, its .sig
                   with exactly one version field, the version, the source link, and the record of this
                   channel, with exactly the keys a prepare run writes (notes a string, pub_date an
                   RFC 3339 date-time), this installer's platform and no other. Then makes release
                   v<ver> a draft with the files (and latest.json for a stable release), downloads
                   them back and compares them byte for byte (else deletes its own draft and stops),
                   publishes it (a stable release as Latest), and downloads the public feed and
                   installer as an installed app does. Run again after a failure: a release that
                   holds exactly these files is taken up, one that holds anything else is refused.

Office server (docs/desktop/OFFICE.md; its own binary, never part of the app's release):
  office-server-dev
                 Run the office server here (cargo run); extra args go to the server, e.g.
                   --listen 127.0.0.1:7420 --data ignore/office-data
  office-server-test
                 cargo test + cargo clippy -D warnings of the office server crate alone
  office-server-build
                 A static Linux binary (x86_64-unknown-linux-musl, release) built in Docker with
                   Rust 1.88, written to desktop/target/office-server-linux/ai-bridge-office-server.
                   Needs Docker; nothing of it goes to dist/
  office-server-release
                 PREPARE: office-server-build, then into dist/office-server-<ver>/ the program
                   (ai-bridge-office-server-<ver>-linux-x64), its .sha256, install-office-server.sh
                   (scripts/office-server/install.sh with the version written in) and
                   ai-bridge-office-server-<ver>-source.txt, the link to its source: the commit it is
                   built from. Uploads nothing. Refuses on changes here that are not committed, when that
                   commit is not on the public main of github.com/Birkankader/ai-bridge-desktop, and when
                   github.com/Birkankader/ai-bridge-releases is missing, not public or empty, or already
                   has a release office-server-v<ver> or a newer one (all before the build). Needs
                   Docker, and gh logged in as the owner.
  office-server-release --publish
                 PUBLISH exactly what that folder holds: release office-server-v<ver> as a draft
                   prerelease, every file downloaded back and compared, then published (a prerelease,
                   never Latest: the app's update feed reads Latest); then install-office-server.sh of
                   the release tagged office-server is replaced, and both addresses are read back.
                   Install command: curl -fsSL <that address> | bash (no root)

Benchmark (bench/harness/README.md; the built-in agent against OpenCode on the same tasks):
  harness-bench [options]
                 Give each task of bench/harness/tasks to the installed app's aib and to opencode
                 (same model and gateway, each in a home of its own, no approvals), grade what they
                 leave with the task's hidden checks, and write report.md under ignore/harness-bench/.
                 Needs AIB_BENCH_API_KEY. --self-test checks the checks without a model; -h lists
                 the options (--tasks, --reps, --harness, --model, --profile, ...)

Benchmark (bench/review/README.md; the app's review of pull requests on changes with known defects):
  review-bench [options]
                 Build the helper program (release), have it review each change of bench/review/cases
                 the way the app reviews a pull request, count what it found, missed and made up,
                 and write report.md under ignore/review-bench/. Needs AIB_BENCH_API_KEY.
                 --self-test checks the cases and the grading without a model; -h lists the options
                 (--cases, --reps, --jobs, --against <results folder>, --model, --profile, ...)

Scripts:
  script-test    Run every scripts/test/*.test.sh: release-desktop, the updater configuration,
                   office-server-release and its installer, source-zip, the cases of the review
                   benchmark and the secret key scan of the precheck skill

Maintenance:
  clear-cache    Delete build outputs: desktop/target, webview/dist, webview/node_modules/.vite, dist/
HELP
}

# ─── Desktop (Tauri) helpers ────────────────────────────────────────────────
# The app version has one source: `[workspace.package] version` in desktop/Cargo.toml, as semver
# (three segments, Cargo and the Tauri bundler need them). Every crate takes it with
# `version.workspace = true`, and Tauri reads the app crate's version because tauri.conf.json has no
# "version" of its own. The two package.json files carry a copy; desktop-version writes it and the
# other desktop-* commands only check it (desktop_sync_version --check).
DESKTOP_CARGO_TOML="desktop/Cargo.toml"
DESKTOP_VERSION_FILES=(
  "desktop/package.json"
  "webview/package.json"
)

# The version in desktop/Cargo.toml's [workspace.package] table.
desktop_semver() {
  local version
  version="$(sed -nE '/^\[workspace\.package\]/,/^\[/{s/^version[[:space:]]*=[[:space:]]*"([^"]*)".*/\1/p;}' \
    "$ROOT/$DESKTOP_CARGO_TOML" | head -1)"
  if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "$DESKTOP_CARGO_TOML: [workspace.package] version must be x.y.z (found '${version:-none}')" >&2
    return 1
  fi
  echo "$version"
}

# The workspace members' manifests, relative to the repository root.
desktop_crate_manifests() {
  local members member
  members="$(sed -nE 's/^members[[:space:]]*=[[:space:]]*\[(.*)\].*/\1/p' "$ROOT/$DESKTOP_CARGO_TOML" | head -1)"
  for member in ${members//,/ }; do
    member="${member//\"/}"
    echo "desktop/$member/Cargo.toml"
  done
}

# The top-level "version" key of a package.json.
desktop_file_version() {
  sed -nE 's/^  "version": "([^"]*)".*/\1/p' "$ROOT/$1" | head -1
}

# desktop_sync_version [--check]
# Write mode copies the Cargo version into the package.json files. Both modes fail when a crate has its
# own version or tauri.conf.json sets one (either would override the single source).
desktop_sync_version() {
  local want file have tmp manifest status=0
  want="$(desktop_semver)" || return 1

  while IFS= read -r manifest; do
    if [[ ! -f "$ROOT/$manifest" ]]; then
      echo "$manifest: workspace member not found" >&2
      status=1
    elif ! grep -qE '^version\.workspace[[:space:]]*=[[:space:]]*true' "$ROOT/$manifest"; then
      echo "$manifest must use 'version.workspace = true' (the version lives in $DESKTOP_CARGO_TOML)" >&2
      status=1
    fi
  done < <(desktop_crate_manifests)

  if grep -qE '^  "version"[[:space:]]*:' "$ROOT/desktop/src-tauri/tauri.conf.json"; then
    echo "desktop/src-tauri/tauri.conf.json must not set \"version\": Tauri reads the app crate's Cargo version" >&2
    status=1
  fi

  for file in "${DESKTOP_VERSION_FILES[@]}"; do
    have="$(desktop_file_version "$file")"
    if [[ "$have" == "$want" ]]; then
      continue
    fi
    if [[ -z "$have" ]]; then
      echo "$file has no top-level \"version\" line" >&2
      status=1
      continue
    fi
    if [[ "${1:-}" == "--check" ]]; then
      echo "$file has version '$have', $DESKTOP_CARGO_TOML has $want (run: bash ./scripts/build.sh desktop-version)" >&2
      status=1
      continue
    fi
    tmp="$ROOT/$file.tmp"
    # -b: keep a CRLF checkout's line endings (MSYS sed drops the CR in text mode).
    sed -b -E "s/^  \"version\": \"[^\"]*\"/  \"version\": \"$want\"/" "$ROOT/$file" > "$tmp"
    mv "$tmp" "$ROOT/$file"
    echo "$file: version $have -> $want"
  done
  return $status
}

# Cargo reads .cargo/config.toml from the working directory, not from --manifest-path, and these
# commands never cd. The same setting through the environment (Rust 1.88 is the machine's toolchain
# and Tauri 2.12 needs 1.90, so pick the newest crate versions that still build on rust-version).
desktop_cargo() {
  CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback cargo "$1" --manifest-path "$ROOT/desktop/Cargo.toml" "${@:2}"
}

# The Tauri CLI is pinned in desktop/package.json; install it when it is not there yet.
desktop_cli_ready() {
  if [[ ! -d "$ROOT/desktop/node_modules/@tauri-apps/cli" ]]; then
    pnpm -C "$ROOT/desktop" install --frozen-lockfile
  fi
}

# The Rust target triple of this machine (`host:` of rustc -vV), the suffix Tauri expects on a sidecar.
desktop_host_triple() {
  rustc -vV | tr -d '\r' | sed -n 's/^host: //p'
}

# ─── Source archive helpers ─────────────────────────────────────────────────

# source_zip_files <root>: the files the corresponding-source archive holds, as names relative to
# <root>, each ended by a NUL: the tracked and not-yet-tracked files that git does not ignore, without
# the build outputs and installs that must never be in it even if an ignore rule is lost, and only
# those that exist. `source-zip` packs this list and `source-zip-check` looks every entry of it up in
# the archive, so the two cannot disagree about what the archive is made of.
source_zip_files() {
  local root="$1" listing name
  listing="$(mktemp)"
  if ! git -C "$root" ls-files -z --cached --others --exclude-standard > "$listing"; then
    rm -f "$listing"
    return 1
  fi
  while IFS= read -r -d '' name; do
    case "$name" in
      dist/* | desktop/target/* | desktop/src-tauri/binaries/* | desktop/src-tauri/gen/* | webview/dist/*) continue ;;
      desktop/organization/*) continue ;;
    esac
    case "/$name/" in
      */node_modules/* | */.git/*) continue ;;
    esac
    [[ -f "$root/$name" ]] || continue
    printf '%s\0' "$name"
  done < "$listing"
  rm -f "$listing"
  # The organization a build is made for (desktop/organization/, AGENTS.md "Organization builds") is
  # git-ignored, yet it is part of the corresponding source of that build: every file of it goes in.
  if [[ "${AI_BRIDGE_ORGANIZATION:-}" != none && -d "$root/desktop/organization" ]]; then
    (cd "$root" && find desktop/organization -type f -print0 | LC_ALL=C sort -z)
  fi
}

case "${1:-}" in
  # --- WebView ---
  wv-install)     pnpm -C "$ROOT/webview" install ;;
  wv-update-browserslist) pnpm -C "$ROOT/webview" update caniuse-lite && pnpm -C "$ROOT/webview" install --frozen-lockfile ;;
  wv-build)       pnpm -C "$ROOT/webview" build ;;
  wv-lint)        pnpm -C "$ROOT/webview" lint ;;
  wv-tsc)         pnpm -C "$ROOT/webview" exec node ./node_modules/typescript/lib/tsc.js ;;
  wv-dev)         pnpm -C "$ROOT/webview" dev "${@:2}" ;;
  wv-test)        pnpm -C "$ROOT/webview" test "${@:2}" ;;
  wv-test-watch)  pnpm -C "$ROOT/webview" test:watch ;;
  wv-test-cov)    pnpm -C "$ROOT/webview" test:coverage ;;
  wv-test-ui)     pnpm -C "$ROOT/webview" test:ui ;;
  wv-bench-stream) AI_BRIDGE_STREAM_BENCHMARK=1 pnpm -C "$ROOT/webview" test src/pages/ChatPage/performance/__tests__/streamingReplay.benchmark.test.ts --maxWorkers=1 --reporter=default "${@:2}" ;;

  # --- Desktop (Tauri) ---
  desktop-version)
    desktop_sync_version "${@:2}"
    ;;
  desktop-test)
    desktop_sync_version --check
    desktop_cargo test --workspace "${@:2}"
    desktop_cargo clippy --workspace --all-targets -- -D warnings
    ;;
  desktop-lint)
    desktop_sync_version --check
    desktop_cargo fmt --all -- --check
    desktop_cargo clippy --workspace --all-targets -- -D warnings
    ;;
  desktop-format)
    desktop_sync_version --check
    desktop_cargo fmt --all
    ;;
  desktop-clean)
    # `cargo clean -p` removes a package's outputs by name, whatever hash they carry, so the
    # outputs of an earlier version go too.
    desktop_cargo clean -p ai-bridge-core -p ai-bridge-agent-tools -p ai-bridge-office-server -p ai-bridge-desktop "${@:2}"
    ;;

  # --- Office server ---
  office-server-dev)
    desktop_cargo run -p ai-bridge-office-server -- "${@:2}"
    ;;
  office-server-test)
    desktop_cargo test -p ai-bridge-office-server "${@:2}"
    desktop_cargo clippy -p ai-bridge-office-server --all-targets -- -D warnings
    ;;
  office-server-build)
    # Built inside a Linux container so this machine needs no musl target or linker. The sources are
    # mounted read-only; the registry and the container's target dir live in named Docker volumes,
    # so a second build is quick and nothing of the container's build lands in desktop/target
    # except the one binary.
    if ! command -v docker >/dev/null 2>&1; then
      echo "office-server-build needs Docker." >&2
      exit 1
    fi
    out="$ROOT/desktop/target/office-server-linux"
    mkdir -p "$out"
    src="$ROOT/desktop"
    case "$(uname -s)" in
      MINGW*|MSYS*|CYGWIN*) src="$(cygpath -w "$src")"; out_mount="$(cygpath -w "$out")" ;;
      *) out_mount="$out" ;;
    esac
    MSYS_NO_PATHCONV=1 docker run --rm \
      -v "$src:/src:ro" \
      -v "$out_mount:/out" \
      -v ai-bridge-office-cargo:/usr/local/cargo/registry \
      -v ai-bridge-office-target:/target \
      -e CARGO_TARGET_DIR=/target \
      -e CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback \
      -w /src \
      rust:1.88-bookworm \
      bash -c 'set -e
        rustup target add x86_64-unknown-linux-musl >/dev/null
        cargo build --release --locked -p ai-bridge-office-server --target x86_64-unknown-linux-musl
        cp /target/x86_64-unknown-linux-musl/release/ai-bridge-office-server /out/
        /out/ai-bridge-office-server --version'
    echo "Built $out/ai-bridge-office-server"
    ;;
  desktop-dev)
    desktop_sync_version --check
    desktop_cli_ready
    # The helper program a chat starts next to the app (the ACP bridge, the computer-use and web MCP
    # servers). `tauri dev` builds only the app, which looks for the helper in its own folder.
    desktop_cargo build -p ai-bridge-agent-tools
    # The webview's own dev server (webview/package.json `dev`), started as a plain node process so
    # it can be stopped from here. `tauri dev` waits for devUrl (http://localhost:5173). It runs in
    # webview/ like `pnpm dev`: Tailwind reads tailwind.config.js and its content globs from the current
    # folder, so started from anywhere else the dev CSS has no utility classes.
    (cd "$ROOT/webview" && exec node ./node_modules/vite/bin/vite.js) &
    vite_pid=$!
    trap 'kill "$vite_pid" 2>/dev/null || true' EXIT
    pnpm -C "$ROOT/desktop" exec tauri dev "${@:2}"
    ;;
  desktop-build)
    case "$(uname -s)" in
      MINGW*|MSYS*|CYGWIN*) ;;
      *) echo "desktop-build produces the Windows NSIS installer for now (tauri.conf.json bundle.targets)." >&2; exit 1 ;;
    esac
    desktop_sync_version --check
    desktop_cli_ready
    target_dir="${CARGO_TARGET_DIR:-$ROOT/desktop/target}"
    echo "=== WebView build ==="
    pnpm -C "$ROOT/webview" build
    # The installed app starts its helper from its own folder. Tauri ships it as a sidecar: the file
    # must be there, named with the target triple, before `tauri build` (it strips the triple again
    # when it puts the file next to the app). Only this build lists the sidecar
    # (tauri.bundle.conf.json); dev, test and clippy builds never see it.
    echo "=== Helper program (ai-bridge-agent-tools, release) ==="
    # Its build.rs then links the Visual C++ runtime statically, as the Tauri CLI has tauri-build do for
    # the app, so the installed app and its helper start without the Visual C++ Redistributable.
    STATIC_VCRUNTIME=true desktop_cargo build --release -p ai-bridge-agent-tools
    triple="$(desktop_host_triple)"
    if [[ -z "$triple" ]]; then
      echo "Could not read the host target triple from rustc -vV" >&2
      exit 1
    fi
    exe=""
    case "$triple" in *windows*) exe=".exe" ;; esac
    mkdir -p "$ROOT/desktop/src-tauri/binaries"
    cp "$target_dir/release/ai-bridge-agent-tools$exe" "$ROOT/desktop/src-tauri/binaries/ai-bridge-agent-tools-$triple$exe"
    # The `aib` command, built with the helper: a resource the installer puts in the install folder's
    # `bin`, the one folder Settings puts on the user's PATH (tauri.bundle.conf.json `resources`).
    cp "$target_dir/release/aib$exe" "$ROOT/desktop/src-tauri/binaries/aib.exe"
    # The default plugin pack's runtime files, a resource the installer puts next to the app
    # (tauri.bundle.conf.json `resources`), so nothing of it is downloaded when a chat first uses it.
    bash "$ROOT/scripts/plugin-pack.sh"
    echo "=== Tauri build (Rust release + NSIS installer) ==="
    # The configurations merged over tauri.conf.json, in order (`tauri build` takes --config more than
    # once). A signature from an earlier build must not be taken for this one's.
    config_args=(--config src-tauri/tauri.bundle.conf.json)
    rm -f "$target_dir"/release/bundle/nsis/*-setup.exe.sig
    if [[ -f "$ROOT/$UPDATER_CONF_REL" ]]; then
      # The public key and the feed: every build that has this file checks that feed. Committing it
      # is intended (a public key is public), so it is merged whether or not this machine can sign.
      updater_conf_check "$ROOT/$UPDATER_CONF_REL"
      config_args+=(--config src-tauri/tauri.updater.conf.json)
      if updater_signing_key_present; then
        # Only a build that can sign asks for the update archive, so everyone else's build works
        # without the private key. The file is a build output (desktop/target/ is ignored).
        mkdir -p "$ROOT/desktop/target"
        echo '{ "bundle": { "createUpdaterArtifacts": true } }' > "$ROOT/desktop/target/tauri.updater-artifacts.conf.json"
        config_args+=(--config target/tauri.updater-artifacts.conf.json)
        echo "Updates: feed and public key from $UPDATER_CONF_REL; the installer is signed."
      else
        echo "Updates: feed and public key from $UPDATER_CONF_REL; no signing key is set, so nothing is signed."
      fi
    else
      echo "Updates: $UPDATER_CONF_REL does not exist, so this build has no update feed."
    fi
    # `devtools` keeps Settings -> Developer tools working in the installed app.
    pnpm -C "$ROOT/desktop" exec tauri build --features devtools "${config_args[@]}" "${@:2}"
    version="$(desktop_semver)"
    # shellcheck disable=SC2012  # newest match by mtime; the names are the bundler's own
    installer="$(ls -t "$target_dir"/release/bundle/nsis/*_"$version"_*-setup.exe 2>/dev/null | head -1)"
    if [[ -z "$installer" ]]; then
      echo "No NSIS installer for version $version under $target_dir/release/bundle/nsis/" >&2
      exit 1
    fi
    # "AI Bridge_0.13.0_x64-setup.exe" -> the architecture between the version and "-setup".
    arch="${installer##*_}"; arch="${arch%-setup.exe}"
    mkdir -p "$ROOT/dist"
    out="$ROOT/dist/ai-bridge-desktop-$version-windows-$arch-setup.exe"
    rm -f "$out.sig"
    cp "$installer" "$out"
    echo "Created: $out"
    if [[ -f "$installer.sig" ]]; then
      cp "$installer.sig" "$out.sig"
      echo "Created: $out.sig"
    elif updater_signing_key_present && [[ -f "$ROOT/$UPDATER_CONF_REL" ]]; then
      echo "A signing key is set but the bundler wrote no ${installer##*/}.sig." >&2
      exit 1
    fi
    ;;

  # --- Source ---
  source-zip)
    version="$(desktop_semver)"
    # The app's release takes the default.
    zip_out="${2:-$ROOT/dist/ai-bridge-desktop-$version-source.zip}"
    resolve_python
    # The files to pack: tracked and not-yet-tracked files that git does not ignore (source_zip_files).
    # source-zip-check reads the very same list, to find every one of them in the archive.
    zip_list="$(mktemp)"
    trap 'rm -f "$zip_list"' EXIT
    source_zip_files "$ROOT" > "$zip_list"
    "${PYTHON[@]}" - "$ROOT" "$zip_out" "$zip_list" <<'PY'
import pathlib
import sys
import zipfile

root = pathlib.Path(sys.argv[1])
output = pathlib.Path(sys.argv[2])
names = pathlib.Path(sys.argv[3]).read_bytes().decode('utf-8').split('\0')
output.parent.mkdir(parents=True, exist_ok=True)
with zipfile.ZipFile(output, 'w', zipfile.ZIP_DEFLATED) as archive:
    for name in sorted(set(names)):
        if name:
            archive.write(root / name, f'ai-bridge-source/{name}')
print(f'Created: {output}')
PY
    # The archive is only worth publishing if it can build itself: a file the build scripts need that
    # an ignore rule kept out of it (the release scripts once were) is found here, not by whoever
    # unpacks it. The same script as `source-zip-check`, so a test can run it on any zip.
    "$BASH" "$ROOT/scripts/build.sh" source-zip-check "$zip_out"
    ;;

  source-zip-check)
    zip_file="${2:-}"
    if [[ -z "$zip_file" || ! -f "$zip_file" ]]; then
      echo "Usage: bash ./scripts/build.sh source-zip-check <zip>  (a source zip made by source-zip)" >&2
      exit 2
    fi
    resolve_python
    unpacked="$(mktemp -d)"
    zip_list="$(mktemp)"
    trap 'rm -rf "$unpacked" "$zip_list"' EXIT
    # Exactly the packed list, first: every file source-zip packs from this checkout (the same git ls-files
    # call and filters, source_zip_files) is in the archive, and every file entry of the archive is one
    # of them (directory entries do not count). The first is what the build needs and the scripts do not
    # name: webview/package.json, the updater example that a script test reads, and the like; the second
    # keeps a file out of the corresponding source that nobody packed. An archive made from another
    # checkout is compared with this one's files and fails.
    if ! source_zip_files "$ROOT" > "$zip_list"; then
      echo "source-zip-check: git cannot list the files of $ROOT, so ${zip_file##*/} cannot be checked against them (it was kept)." >&2
      exit 1
    fi
    # Presence, second: the files the archive's build.sh needs, against its own contents. They come
    # from the text of the scripts (the `source`/`$ROOT/...sh` lines of build.sh and of what it names)
    # and from the glob of the script-test arm, read in this checkout: a test script that is here and
    # not in the archive is exactly what a stale ignore rule produces.
    if ! "${PYTHON[@]}" - "$ROOT" "$zip_file" "$unpacked" "$zip_list" <<'PY'
import pathlib
import re
import sys
import zipfile

root = pathlib.Path(sys.argv[1])
archive = pathlib.Path(sys.argv[2])
unpacked = pathlib.Path(sys.argv[3])
packed = {n for n in pathlib.Path(sys.argv[4]).read_bytes().decode('utf-8').split('\0') if n}
prefix = 'ai-bridge-source/'

try:
    with zipfile.ZipFile(archive) as opened:
        entries = [n for n in opened.namelist() if not n.endswith('/')]
        members = {n[len(prefix):] for n in entries if n.startswith(prefix)}
        opened.extractall(unpacked)
except (zipfile.BadZipFile, OSError) as error:
    print(f'{archive.name} cannot be unpacked: {error}', file=sys.stderr)
    sys.exit(1)
top = unpacked / 'ai-bridge-source'

# A shell file's references to other shell files of the repository: `source "$ROOT/scripts/x.sh"`,
# `"$ROOT/x.sh"`, and the same with $REPO (the test scripts' name for the root). Comments are skipped.
reference = re.compile(r'(?<![\w$])\$\{?(?:ROOT|REPO)\}?"?/([A-Za-z0-9_./-]+\.sh)\b')

def references(path):
    found = []
    for line in path.read_text(encoding='utf-8', errors='replace').splitlines():
        if not line.lstrip().startswith('#'):
            found += reference.findall(line)
    return found

# name -> why it is missing. A file the build scripts name or run gets that reason, which says more than
# the general one that it was packed.
problems = {}
for name in packed - members:
    problems[name] = 'packed by source-zip, absent from the archive'
# The other direction: a file entry (a directory entry is not one) that is not in the packed list, under
# the archive's folder or outside it.
for entry in entries:
    if not (entry.startswith(prefix) and entry[len(prefix):] in packed):
        problems[entry] = 'in the archive, not packed by source-zip'
queue = [('scripts/build.sh', 'the archive has no build script')]
build = top / 'scripts' / 'build.sh'
if 'scripts/build.sh' in members:
    # The scripts script-test runs: the glob of its arm, expanded in this checkout.
    arm = re.search(r'for\s+\w+\s+in\s+"?\$\{?ROOT\}?"?/(\S*\*\S*?)\s*;', build.read_text(encoding='utf-8', errors='replace'))
    if arm is None:
        problems['scripts/build.sh'] = 'the list of scripts that script-test runs was not found in it'
    else:
        wanted = sorted(p.relative_to(root).as_posix() for p in root.glob(arm.group(1)) if p.is_file())
        if not wanted:
            problems[arm.group(1)] = 'script-test has nothing to run in this checkout'
        queue += [(name, 'run by script-test') for name in wanted]

seen = set()
while queue:
    name, why = queue.pop()
    if name in seen:
        continue
    seen.add(name)
    if name not in members:
        problems[name] = why
        continue
    queue += [(ref, f'named by {name}') for ref in references(top / name)]

if problems:
    print('The archive is not exactly what source-zip packs, or lacks scripts its build needs:', file=sys.stderr)
    for name in sorted(problems):
        print(f'  {name} ({problems[name]})', file=sys.stderr)
    sys.exit(1)
PY
    then
      rm -f "$zip_file"
      echo "source-zip-check: ${zip_file##*/} is not exactly the files source-zip packs, with the scripts its build.sh needs, so it was deleted." >&2
      echo "  A file that git ignores is not packed; see: git check-ignore -v <file> and .gitignore (scripts/ is a whitelist)." >&2
      echo "  A file entry that source-zip did not pack was added to the archive afterwards; make the archive again with source-zip." >&2
      exit 1
    fi
    # Running: the archive's own build.sh starts and prints its help (it sources its scripts first).
    if ! help_text="$(cd "$unpacked/ai-bridge-source" && "$BASH" ./scripts/build.sh -h 2>&1)" || [[ "$help_text" != *"Usage: bash ./scripts/build.sh"* ]]; then
      rm -f "$zip_file"
      echo "source-zip-check: 'bash ./scripts/build.sh -h' does not work in an unpacked ${zip_file##*/}, so it was deleted:" >&2
      printf '%s\n' "$help_text" | head -20 | sed 's/^/  /' >&2
      exit 1
    fi
    zip_count="$(tr -cd '\0' < "$zip_list" | wc -c | tr -d '[:space:]')"
    echo "source-zip-check: ${zip_file##*/} holds exactly the $zip_count files source-zip packs, holds every script its build.sh needs, and build.sh -h runs in it."
    ;;

  release-desktop)
    release_desktop "$ROOT" "$(desktop_semver)" "${@:2}"
    ;;

  office-server-release)
    office_release "$ROOT" "$(desktop_semver)" "${@:2}"
    ;;

  plugin-pack)
    bash "$ROOT/scripts/plugin-pack.sh" "${@:2}"
    ;;

  # --- Scripts ---
  script-test)
    script_test_status=0
    for script_test in "$ROOT"/scripts/test/*.test.sh; do
      echo "=== ${script_test##*/} ==="
      bash "$script_test" || script_test_status=1
    done
    exit "$script_test_status"
    ;;

  # --- Benchmark ---
  harness-bench)
    resolve_python
    "${PYTHON[@]}" "$ROOT/bench/harness/run.py" "${@:2}"
    ;;
  review-bench)
    resolve_python
    review_bench_builds=true
    for review_bench_arg in "${@:2}"; do
      case "$review_bench_arg" in
        # What only reads the cases or earlier results, and a program that is already built.
        -h|--help|--list|--self-test|--report|--report=*|--regrade|--regrade=*|--program|--program=*)
          review_bench_builds=false ;;
      esac
    done
    if [ "$review_bench_builds" = true ]; then
      # In release, as the app ships it: a turn of the agent needs more stack than a debug build has.
      desktop_cargo build --release -p ai-bridge-agent-tools
    fi
    "${PYTHON[@]}" "$ROOT/bench/review/run.py" "${@:2}"
    ;;

  # --- Maintenance ---
  clear-cache)
    "$ROOT/clear-cache.sh"
    ;;

  # --- Help ---
  -h|--help|"")
    usage
    ;;
  *)
    echo "Unknown command: $1" >&2
    usage >&2
    exit 1
    ;;
esac
