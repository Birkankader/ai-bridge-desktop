#!/usr/bin/env bash
# plugin-pack.sh - fill desktop/src-tauri/plugin-pack, the runtime files of the default plugin pack.
#
# The app's own plugins (desktop/crates/ai-bridge-core/src/native/bundled/plugins/) are compiled into
# the app: their skills, hooks and server definitions. What they run is here, and the installer puts
# this folder next to the app (tauri.bundle.conf.json `resources`):
#
#   node_modules/   context-mode, @playwright/cli and @ast-grep/cli at the exact versions of
#                   scripts/plugin-pack/package-lock.json (`npm ci`, no install scripts)
#   bin/            uv (Serena's installer), ast-grep, and playwright-cli shims for PowerShell, cmd
#                   and Git Bash; the built-in agent's commands find them on PATH
#   pack.json       what was installed, for Settings and the health checks
#
# Every download is pinned: npm checks each package against the lock's integrity hash, and uv is
# checked against the SHA-256 below. Nothing here is fetched at run time. Update the versions with the
# steps in docs/desktop/PLUGIN_PACK.md.
#
# Usage: bash ./scripts/plugin-pack.sh [out-dir]   (called by `build.sh plugin-pack` and desktop-build)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/desktop/src-tauri/plugin-pack}"
SRC="$ROOT/scripts/plugin-pack"

UV_VERSION="0.13.10"

# shellcheck source=scripts/resolve-python.sh
source "$ROOT/scripts/resolve-python.sh"

uv_asset() {
  case "$(uname -s)-$(uname -m)" in
    MINGW*-x86_64|MSYS*-x86_64|CYGWIN*-x86_64) echo "uv-x86_64-pc-windows-msvc.zip 297b3881fe1adfb922becc2c1613202abb41dc83ea5ff43d472aa087ca1f8683" ;;
    MINGW*-aarch64|MSYS*-aarch64|MINGW*-arm64|MSYS*-arm64) echo "uv-aarch64-pc-windows-msvc.zip f223bcd3fa010174ffeeb885cc1d5334bb81388640c65baa5b8b42b47017337e" ;;
    Linux-x86_64) echo "uv-x86_64-unknown-linux-gnu.tar.gz bf65ac1a0af10f92c522d91ac096c7c0a39657647b155577e7836c2cbbb4526c" ;;
    *) echo "" ;;
  esac
}

command -v npm >/dev/null || { echo "plugin-pack: npm is needed to build the plugin pack." >&2; exit 1; }
command -v curl >/dev/null || { echo "plugin-pack: curl is needed to build the plugin pack." >&2; exit 1; }
resolve_python 9 || { echo "plugin-pack: Python 3.9+ is needed to unpack uv." >&2; exit 1; }

STAGE="$OUT.incoming"
rm -rf "$STAGE"
mkdir -p "$STAGE/bin"
trap 'rm -rf "$STAGE"' EXIT

echo "=== Plugin pack: npm packages (exact lock) ==="
cp "$SRC/package.json" "$SRC/package-lock.json" "$STAGE/"
npm ci --omit=dev --ignore-scripts --no-audit --no-fund --prefix "$STAGE" >/dev/null
rm -f "$STAGE/package.json" "$STAGE/package-lock.json" "$STAGE/node_modules/.package-lock.json"
# The binary of this platform's @ast-grep/cli package (an optional dependency npm picked by os/cpu).
astgrep="$(ls "$STAGE"/node_modules/@ast-grep/cli-*/ast-grep* 2>/dev/null | grep -v '\.d\.ts$' | head -1 || true)"
if [[ -z "$astgrep" ]]; then
  echo "plugin-pack: npm did not install an ast-grep binary for this platform." >&2
  exit 1
fi
mv "$astgrep" "$STAGE/bin/"
# Only the binary is used: the JavaScript wrapper and its platform lookup are not.
rm -rf "$STAGE/node_modules/@ast-grep" "$STAGE/node_modules/detect-libc"

echo "=== Plugin pack: uv $UV_VERSION (checked against its SHA-256) ==="
read -r asset sha <<<"$(uv_asset)"
if [[ -n "${asset:-}" ]]; then
  curl -fsSL --retry 3 -o "$STAGE/$asset" "https://github.com/astral-sh/uv/releases/download/$UV_VERSION/$asset"
  "${PYTHON[@]}" - "$STAGE/$asset" "$sha" "$STAGE/bin" <<'PY'
import hashlib, sys, tarfile, zipfile, pathlib, os, stat
archive, expected, target = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
digest = hashlib.sha256(pathlib.Path(archive).read_bytes()).hexdigest()
if digest != expected:
    sys.exit(f"plugin-pack: {archive} has SHA-256 {digest}, expected {expected}")
names = {"uv", "uvx", "uv.exe", "uvx.exe"}
if archive.endswith(".zip"):
    with zipfile.ZipFile(archive) as z:
        for info in z.infolist():
            name = pathlib.PurePosixPath(info.filename).name
            if name in names:
                (target / name).write_bytes(z.read(info))
else:
    with tarfile.open(archive) as t:
        for member in t.getmembers():
            name = pathlib.PurePosixPath(member.name).name
            if member.isfile() and name in names:
                path = target / name
                path.write_bytes(t.extractfile(member).read())
                path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
os.remove(archive)
PY
else
  echo "plugin-pack: no pinned uv for $(uname -s)-$(uname -m); Serena will report a missing dependency."
fi

echo "=== Plugin pack: command shims ==="
# playwright-cli for PowerShell and cmd, and for Git Bash (which does not run .cmd files by bare name).
printf '@echo off\r\nnode "%%~dp0..\\node_modules\\@playwright\\cli\\playwright-cli.js" %%*\r\n' >"$STAGE/bin/playwright-cli.cmd"
printf '#!/bin/sh\nexec node "$(dirname "$0")/../node_modules/@playwright/cli/playwright-cli.js" "$@"\n' >"$STAGE/bin/playwright-cli"
chmod +x "$STAGE/bin/playwright-cli"

echo "=== Plugin pack: manifest ==="
"${PYTHON[@]}" - "$STAGE" "$SRC/package-lock.json" "$UV_VERSION" <<'PY'
import json, sys, pathlib
stage, lock, uv = pathlib.Path(sys.argv[1]), json.loads(pathlib.Path(sys.argv[2]).read_text()), sys.argv[3]
packages = {name.removeprefix("node_modules/"): info["version"]
            for name, info in lock["packages"].items()
            if name and ((stage / name).is_dir() or name == "node_modules/@ast-grep/cli")}
binaries = sorted(p.name for p in (stage / "bin").iterdir())
(stage / "pack.json").write_text(json.dumps({"schemaVersion": 1, "npm": packages, "uv": uv, "bin": binaries}, indent=2) + "\n")
PY

# Replaced as a whole; a folder another program has open (a shell inside it) is emptied and refilled.
if ! rm -rf "$OUT" 2>/dev/null; then
  find "$OUT" -mindepth 1 -delete
fi
if [[ -d "$OUT" ]]; then
  cp -a "$STAGE"/. "$OUT"/
  rm -rf "$STAGE"
else
  mv "$STAGE" "$OUT"
fi
trap - EXIT
echo "Plugin pack: $OUT"
