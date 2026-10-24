#!/usr/bin/env bash
# build.sh - unified build script
# Usage: bash ./scripts/build.sh <command>
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# Python 3 lookup (python3, python, py -3) for source-zip and update-repo-test.
# shellcheck source=scripts/resolve-python.sh
source "$ROOT/scripts/resolve-python.sh"

# ─── Build environment resolution (single decision point) ───────────────────
# Maps each build command to a build environment, which selects which root .env
# file the backend (esbuild) and webview (vite) load:
#
#   production   → dist, build-plugin, release-site (.env.production)
#   staging      → run-ide, run-ide-installed    (.env.staging)
#   development  → everything else               (.env.development)
#
# An explicit BUILD_ENV in the caller's environment always wins, so a developer
# can force any environment for any command (e.g. BUILD_ENV=production be-build).
resolve_build_env() {
  local cmd="$1"
  if [[ -n "${BUILD_ENV:-}" ]]; then
    echo "$BUILD_ENV"
    return
  fi
  case "$cmd" in
    dist|build-plugin|release-site) echo "production" ;;
    run-ide|run-ide-installed)    echo "staging" ;;
    *)                            echo "development" ;;
  esac
}

# BUILD_ENV doubles as vite's mode (vite.config.ts reads process.env.BUILD_ENV).
BUILD_ENV="$(resolve_build_env "${1:-}")"
export BUILD_ENV

# ─── Build-time .env loading ────────────────────────────────────────────────
# The root .env is the single source of build-time env. We load the resolved
# environment's file (then plain .env as a fallback) and export its keys into the
# environment, so the backend (esbuild) and webview (vite) receive them through
# process.env — the single channel.
#
# Build-time injection is OPT-IN via a leading underscore: only keys named
# `_FOO` are collected into BUILD_INJECT_KEYS and baked into the backend bundle
# (esbuild replaces `process.env._FOO` with the literal value). Plain keys stay
# runtime-only. The webview (vite) filters by its own prefix (VITE_/AI_BRIDGE_PUBLIC_).
export BUILD_INJECT_KEYS=""

# Load a single .env file: export each KEY=VALUE line (skipping comments/blanks)
# and record its key name. The first file to define a key wins, so an ambient or
# environment-specific value is never clobbered by the plain .env fallback.
load_env_file() {
  local file="$1"
  [[ -f "$file" ]] || return 0
  while IFS= read -r raw || [[ -n "$raw" ]]; do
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
    # Only keys with a leading underscore are baked into the backend bundle at
    # build time (esbuild define). The underscore is the opt-in convention for
    # build-time injection — everything else stays runtime-only. So adding a
    # plain key to .env never silently bakes it into the bundle.
    case "$key" in
      _*)
        case " $BUILD_INJECT_KEYS " in
          *" $key "*) ;;
          *) BUILD_INJECT_KEYS="$BUILD_INJECT_KEYS $key" ;;
        esac
        ;;
    esac
    # Export every key regardless: vite (loadEnv) reads its prefixed vars
    # (VITE_/AI_BRIDGE_PUBLIC_) from process.env, so the webview build needs them too.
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

usage() {
  cat <<'HELP'
Usage: bash ./scripts/build.sh <command>

Backend (backend/):
  be-install     pnpm install
  be-build       pnpm build
  be-lint        pnpm lint
  be-dev         pnpm dev
  be-preview     Serve the built backend (uses PORT / WEBVIEW_DIR)
  be-test        pnpm test
  be-test-cov    pnpm test:coverage (coverage report)
  be-native-test cargo test for the native win32 helper (Windows only)
  be-bench-runtime Measure process-tree resource sampling (synthetic local workload)

WebView (webview/):
  wv-install     pnpm install
  wv-update-browserslist Refresh the caniuse-lite (browserslist) DB in the lockfile
  wv-build       pnpm build
  wv-lint        pnpm lint
  wv-tsc         tsc
  wv-dev         pnpm dev
  wv-test        pnpm test (extra args go to vitest, e.g. a path filter)
  wv-test-watch  pnpm test:watch
  wv-test-cov    pnpm test:coverage (coverage report)
  wv-test-ui     pnpm test:ui (browser dashboard)
  wv-bench-startup Measure built WebView startup in Chromium (fixture backend)
  wv-bench-stream Replay 100/1000/10000-entry streaming fixtures
  ide-perf-launch Prepare/launch/stop an isolated Windows IDE performance sandbox
  ide-bench      Measure startup and a synthetic conversation inside the sandbox JCEF
  ide-bench-check Check the JCEF benchmark script syntax without opening an IDE
  ide-sampler-test Validate IDE resource aggregation and process identity guards
  ide-fixture-test Validate full conversation loading and streamed fixture events

CLI / ai-bridge (cli/):
  cli-test       Run bats test suite (passes extra args to bats)
  standalone-tgz Create dist/ai-bridge-standalone-v<ver>.tgz
                   (backend + webview for Standalone mode; requires be-build + wv-build)
  ai-bridge-cli-tgz    Create dist/ai-bridge-cli-v<ver>.tar.gz from cli/{bin,lib,commands,locales,uninstall.sh}

Plugin (Gradle):
  build          gradlew build
  run-ide        gradlew runIde (AI_BRIDGE_DEV_MODE=true)
                   PLATFORM_VERSION=<ver> overrides IDE version
                   PLATFORM_TYPE=<IC|RD> picks the IDE product (default IC)
                   e.g. PLATFORM_VERSION=2026.1.2 ./scripts/build.sh run-ide
                        PLATFORM_VERSION=2025.3.2 ./scripts/build.sh run-ide
                        PLATFORM_TYPE=RD PLATFORM_VERSION=2026.1.2 ./scripts/build.sh run-ide
                   Each version gets an isolated sandbox under build/idea-sandbox/.
  run-ide-installed
                 Launch a cached IDE directly with a pre-built plugin zip installed.
                   Useful when source compilation against the target IDE fails
                   (e.g. forward-compat testing on a newer IDE without bumping build chain).
                   Requires: PLATFORM_VERSION=<ver> and an existing
                   build/distributions/*.zip from a previous buildPlugin run.
  build-plugin   gradlew buildPlugin
  source-zip     Package the corresponding tracked/added source (Python 3: python3, python or py -3)
  release-site   Build, verify and prepare a custom update repository in the
                   personel-website checkout; pass <website-path> [--publish]
                   --publish pushes release files to main and triggers Netlify
                   Needs JDK 17 and Python 3.11+.
  update-repo-test
                 Test custom update repository archive and version validation (Python 3.11+)
  clean          gradlew clean
  test           gradlew test (extra args go to gradle, e.g. --tests '*FooTest*')
  test-cov       gradlew koverHtmlReport (Kotlin coverage)
  verify-plugin  gradlew verifyPlugin (runs JetBrains Plugin Verifier across
                   the pluginVerification.ides matrix in build.gradle.kts)

Vendored sources:
  sync-announcement-core
                 Copy www/packages/announcement-core/src (source of truth) into
                   webview/src/vendor/announcement-core (idempotent; wipes + recopies).
                   Run after changing the www announcement-core package.

Combined:
  full-build     be-build + wv-build + gradlew build
  dist           be-build + wv-build + gradlew buildPlugin
  all            be-build + wv-build + gradlew build + runIde
  clear-cache    Delete build caches/outputs
HELP
}

case "${1:-}" in
  # --- Backend ---
  be-install)     pnpm -C "$ROOT/backend" install ;;
  be-build)       pnpm -C "$ROOT/backend" build ;;
  be-lint)        pnpm -C "$ROOT/backend" lint ;;
  be-dev)         pnpm -C "$ROOT/backend" dev ;;
  be-preview)     node "$ROOT/backend/dist/backend.mjs" ;;
  be-test)        pnpm -C "$ROOT/backend" test "${@:2}" ;;
  be-test-cov)    pnpm -C "$ROOT/backend" test:coverage ;;
  be-bench-runtime) pnpm -C "$ROOT/backend" exec tsx bench/runtime-resources.ts "${@:2}" ;;
  # In the crate, so cargo reads its .cargo/config.toml (the static CRT) as the build does.
  be-native-test) (cd "$ROOT/backend/native/win-job" && cargo test --release --locked "${@:2}") ;;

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
  wv-bench-startup) node "$ROOT/scripts/benchmark-startup.mjs" "${@:2}" ;;
  wv-bench-stream) AI_BRIDGE_STREAM_BENCHMARK=1 pnpm -C "$ROOT/webview" test src/pages/ChatPage/performance/__tests__/streamingReplay.benchmark.test.ts --maxWorkers=1 --reporter=default "${@:2}" ;;

  # --- CLI / ai-bridge packaging ---
  cli-test)
    bash "$ROOT/cli/run-tests.sh" "${@:2}"
    ;;
  standalone-tgz)
    version=$(grep -E '"version"' "$ROOT/backend/package.json" | head -1 \
              | sed -E 's/.*"version"[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/')
    if [[ -z "$version" ]]; then
      echo "Could not read version from backend/package.json" >&2; exit 1
    fi
    if [[ ! -f "$ROOT/backend/dist/backend.mjs" ]]; then
      echo "backend/dist/backend.mjs not found. Run 'be-build' first." >&2; exit 1
    fi
    if [[ ! -f "$ROOT/backend/dist/account-cli.mjs" ]]; then
      echo "backend/dist/account-cli.mjs not found. Run 'be-build' first." >&2; exit 1
    fi
    if [[ ! -f "$ROOT/backend/dist/agent-tools.mjs" ]]; then
      echo "backend/dist/agent-tools.mjs not found. Run 'be-build' first." >&2; exit 1
    fi
    if [[ ! -d "$ROOT/backend/dist/node_modules/@lydell/node-pty" ]]; then
      echo "backend/dist/node_modules (node-pty runtime) not found. Run 'be-build' first." >&2; exit 1
    fi
    if [[ ! -d "$ROOT/webview/dist" ]]; then
      echo "webview/dist not found. Run 'wv-build' first." >&2; exit 1
    fi
    mkdir -p "$ROOT/dist"
    stage="$ROOT/dist/.stage-standalone-v$version"
    rm -rf "$stage"
    mkdir -p "$stage/webview"
    cp "$ROOT/backend/dist/backend.mjs" "$stage/"
    cp "$ROOT/backend/dist/account-cli.mjs" "$stage/"
    cp "$ROOT/backend/dist/agent-tools.mjs" "$stage/"
    cp "$ROOT/backend/dist/win-job-wrapper.ps1" "$stage/"
    cp "$ROOT/backend/dist/win-bash-env.sh" "$stage/"
    # Optional: be-build leaves the native helper out on a machine without a
    # Rust toolchain, and Windows then uses the PowerShell fallbacks.
    assets=(account-cli.mjs agent-tools.mjs backend.mjs win-job-wrapper.ps1 win-bash-env.sh)
    if [[ -f "$ROOT/backend/dist/ai-bridge-job.exe" ]]; then
      cp "$ROOT/backend/dist/ai-bridge-job.exe" "$stage/"
      assets+=(ai-bridge-job.exe)
    else
      echo "WARNING: backend/dist/ai-bridge-job.exe not found; Windows will use the PowerShell fallbacks." >&2
    fi
    # node-pty runtime (native addon + worker files for six platforms) beside the bundle:
    # backend.mjs keeps @lydell/node-pty external and resolves it from here.
    cp -R "$ROOT/backend/dist/node_modules" "$stage/"
    find "$stage/node_modules" -name spawn-helper -exec chmod 755 {} +
    assets+=(node_modules)
    cp -R "$ROOT/webview/dist/." "$stage/webview/"
    out="$ROOT/dist/ai-bridge-standalone-v$version.tgz"
    tar -czf "$out" -C "$stage" "${assets[@]}" webview
    rm -rf "$stage"
    echo "Created: $out"
    ;;
  ai-bridge-cli-tgz)
    version=$(grep -E '"version"' "$ROOT/backend/package.json" | head -1 \
              | sed -E 's/.*"version"[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/')
    if [[ -z "$version" ]]; then
      echo "Could not read version from backend/package.json" >&2; exit 1
    fi
    mkdir -p "$ROOT/dist"
    stage="$ROOT/dist/.stage-ai-bridge-cli-v$version"
    rm -rf "$stage"
    mkdir -p "$stage"
    cp -R "$ROOT/cli/bin" "$stage/"
    cp -R "$ROOT/cli/lib" "$stage/"
    cp -R "$ROOT/cli/commands" "$stage/"
    cp -R "$ROOT/cli/locales" "$stage/"
    cp "$ROOT/cli/uninstall.sh" "$stage/"
    chmod +x "$stage/bin/ai-bridge" "$stage/uninstall.sh"
    out="$ROOT/dist/ai-bridge-cli-v$version.tar.gz"
    tar -czf "$out" -C "$stage" .
    rm -rf "$stage"
    echo "Created: $out"
    ;;

  # --- Vendored sources ---
  sync-announcement-core)
    bash "$ROOT/scripts/sync-announcement-core.sh"
    ;;

  # --- Plugin (Gradle) ---
  ide-perf-launch) node "$ROOT/scripts/ide-performance-launch.mjs" "${@:2}" ;;
  ide-bench)      node "$ROOT/scripts/benchmark-jcef.mjs" "${@:2}" ;;
  ide-bench-check) node --check "$ROOT/scripts/benchmark-jcef.mjs" ;;
  ide-sampler-test) node --test "$ROOT/scripts/jcef-resource-sampler.test.mjs" ;;
  ide-fixture-test) node --test "$ROOT/scripts/jcef-conversation-fixture.test.mjs" ;;
  build)          "$ROOT/gradlew" -p "$ROOT" build ;;
  run-ide)
    if [[ -n "${PLATFORM_VERSION:-}" ]]; then
      echo "=== runIde on IntelliJ ${PLATFORM_VERSION} ==="
      AI_BRIDGE_DEV_MODE=true "$ROOT/gradlew" -p "$ROOT" runIde "-PplatformVersion=${PLATFORM_VERSION}"
    else
      AI_BRIDGE_DEV_MODE=true "$ROOT/gradlew" -p "$ROOT" runIde
    fi
    ;;
  run-ide-installed)
    if [[ -z "${PLATFORM_VERSION:-}" ]]; then
      echo "PLATFORM_VERSION is required (e.g. PLATFORM_VERSION=2026.1.2)" >&2
      exit 1
    fi
    plugin_zip=$(ls -t "$ROOT/build/distributions"/*.zip 2>/dev/null | head -1)
    if [[ -z "$plugin_zip" ]]; then
      echo "No plugin zip found in build/distributions/. Run 'build-plugin' first." >&2
      exit 1
    fi
    ide_root=$(find "$HOME/.gradle/caches" -type d -name "idea-${PLATFORM_VERSION}*" 2>/dev/null | head -1)
    if [[ -z "$ide_root" ]] || [[ ! -x "$ide_root/MacOS/idea" ]]; then
      echo "IDE ${PLATFORM_VERSION} not found in Gradle cache." >&2
      echo "Run 'PLATFORM_VERSION=${PLATFORM_VERSION} ./scripts/build.sh run-ide' once to trigger download" >&2
      echo "(compile may fail — that's OK, the IDE binary will still be cached)." >&2
      exit 1
    fi
    sandbox="$ROOT/build/idea-installed-sandbox/IU-${PLATFORM_VERSION}"
    mkdir -p "$sandbox/config" "$sandbox/system" "$sandbox/plugins" "$sandbox/log"
    echo "=== Installing $(basename "$plugin_zip") into 2026 sandbox ==="
    rm -rf "$sandbox/plugins"/ai-bridge 2>/dev/null || true
    unzip -q -o "$plugin_zip" -d "$sandbox/plugins"

    # macOS rejects launching IntelliJ binaries that aren't inside a proper .app
    # bundle. Wrap the gradle-cache Contents/ directory in a symlinked .app.
    app_wrapper="$sandbox/IDE.app"
    rm -rf "$app_wrapper"
    mkdir -p "$app_wrapper"
    ln -s "$ide_root" "$app_wrapper/Contents"

    # Inject sandbox paths via idea.properties (read by IDEA_PROPERTIES env var).
    cat > "$sandbox/idea.properties" <<EOF
idea.config.path=$sandbox/config
idea.system.path=$sandbox/system
idea.plugins.path=$sandbox/plugins
idea.log.path=$sandbox/log
EOF

    echo "=== Launching IDE ${PLATFORM_VERSION} ==="
    echo "    sandbox: $sandbox"
    echo "    app:     $app_wrapper"
    echo "    log:     $sandbox/log/idea.log"
    IDEA_PROPERTIES="$sandbox/idea.properties" open -n -a "$app_wrapper"
    echo "    status:  open command issued (IDE launches asynchronously via LaunchServices)"
    ;;
  build-plugin)   "$ROOT/gradlew" -p "$ROOT" buildPlugin ;;
  release-site)   bash "$ROOT/distribution/release_site.sh" "${@:2}" ;;
  update-repo-test) resolve_python 11; "${PYTHON[@]}" -m unittest discover -s "$ROOT/distribution" -p 'test_*.py' ;;
  source-zip)
    resolve_python
    "${PYTHON[@]}" - "$ROOT" <<'PY'
import pathlib
import re
import subprocess
import sys
import zipfile

root = pathlib.Path(sys.argv[1])
version = re.search(r'^pluginVersion=(.+)$', (root / 'gradle.properties').read_text(), re.M).group(1)
paths = subprocess.check_output(
    ['git', '-C', str(root), 'ls-files', '-z', '--cached', '--others', '--exclude-standard'],
).decode().split('\0')
# Include initialized submodule sources (the optional CLI test runner) so the
# corresponding source archive is testable without Git's private metadata.
for entry in subprocess.check_output(['git', '-C', str(root), 'ls-files', '--stage', '-z']).decode().split('\0'):
    if not entry.startswith('160000 '):
        continue
    submodule = entry.split('\t', 1)[1]
    directory = root / submodule
    if not (directory / '.git').exists():
        continue
    nested = subprocess.check_output(['git', '-C', str(directory), 'ls-files', '-z']).decode().split('\0')
    paths.extend(f'{submodule}/{name}' for name in nested if name)
output = root / 'dist' / f'ai-bridge-{version}-source.zip'
output.parent.mkdir(exist_ok=True)
with zipfile.ZipFile(output, 'w', zipfile.ZIP_DEFLATED) as archive:
    for name in sorted(set(paths)):
        path = root / name
        if name and path.is_file():
            archive.write(path, f'ai-bridge-source/{name}')
print(f'Created: {output}')
PY
    ;;
  clean)          "$ROOT/gradlew" -p "$ROOT" clean ;;
  test)           "$ROOT/gradlew" -p "$ROOT" test "${@:2}" ;;
  test-cov)       "$ROOT/gradlew" -p "$ROOT" koverHtmlReport ;;
  verify-plugin)  "$ROOT/gradlew" -p "$ROOT" verifyPlugin ;;

  # --- Combined ---
  full-build)
    echo "=== Backend build ==="
    pnpm -C "$ROOT/backend" build
    echo "=== WebView build ==="
    pnpm -C "$ROOT/webview" build
    echo "=== Plugin build ==="
    "$ROOT/gradlew" -p "$ROOT" build
    ;;
  dist)
    echo "=== Backend build ==="
    pnpm -C "$ROOT/backend" build
    echo "=== WebView build ==="
    pnpm -C "$ROOT/webview" build
    echo "=== Plugin buildPlugin ==="
    "$ROOT/gradlew" -p "$ROOT" buildPlugin
    ;;
  all)
    echo "=== Backend build ==="
    pnpm -C "$ROOT/backend" build
    echo "=== WebView build ==="
    pnpm -C "$ROOT/webview" build
    echo "=== Plugin build ==="
    "$ROOT/gradlew" -p "$ROOT" build
    echo "=== RunIde ==="
    if [[ -n "${PLATFORM_VERSION:-}" ]]; then
      echo "    on IntelliJ ${PLATFORM_VERSION}"
      AI_BRIDGE_DEV_MODE=true "$ROOT/gradlew" -p "$ROOT" runIde "-PplatformVersion=${PLATFORM_VERSION}"
    else
      AI_BRIDGE_DEV_MODE=true "$ROOT/gradlew" -p "$ROOT" runIde
    fi
    ;;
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
