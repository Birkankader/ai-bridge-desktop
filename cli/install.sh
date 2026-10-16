#!/usr/bin/env bash
# install.sh — bootstrap installer for the acme CLI.
#
# This independent launcher has no configured release repository.
# Build local artifacts using scripts/build.sh. A publisher may explicitly set
# ACME_RELEASE_REPO to their own repository after publishing matching assets.

set -euo pipefail

ACME_HOME="${ACME_HOME:-$HOME/.claude-code-for-acme}"
ACME_RELEASE_REPO="${ACME_RELEASE_REPO:-}"
if [[ -z "$ACME_RELEASE_REPO" ]]; then
  printf '%s\n' 'No Acme release repository is configured. Use the supplied local build artifacts.' >&2
  exit 1
fi

say() { printf '%s\n' "$*"; }
err() { printf 'Error: %s\n' "$*" >&2; }

# ─── 1. pre-checks ───────────────────────────────────────────

for cmd in curl tar; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    err "'$cmd' is required but not installed."
    exit 1
  fi
done

# ─── 2. resolve latest version (or honor ACME_VERSION override) ───

if [[ -n "${ACME_VERSION:-}" ]]; then
  version="${ACME_VERSION#v}"
else
  say "Looking up latest release from $ACME_RELEASE_REPO..."
  api_url="https://api.github.com/repos/${ACME_RELEASE_REPO}/releases/latest"
  api_body=$(curl -fsSL --max-time 10 "$api_url" 2>/dev/null) || {
    err "Could not fetch latest release. Network problem?"
    exit 1
  }
  if [[ "$api_body" =~ \"tag_name\"[[:space:]]*:[[:space:]]*\"([^\"]+)\" ]]; then
    tag="${BASH_REMATCH[1]}"
    version="${tag#v}"
  else
    err "Could not parse release tag from API response."
    exit 1
  fi
fi

say "Installing claude-code-for-acme (acme) v${version}..."

# ─── 3. confirm overwrite if already installed ─────────────────

if [[ -f "$ACME_HOME/.acme-version" ]]; then
  existing=$(cat "$ACME_HOME/.acme-version" 2>/dev/null || printf 'unknown')
  printf 'Existing installation v%s detected. Overwrite? (Y/n): ' "$existing"
  # `curl | bash` makes stdin a pipe (not a TTY), so [[ -t 0 ]] is false even
  # when a human is at the keyboard. Read from /dev/tty so the prompt is
  # honored. Only when /dev/tty is unreadable (true non-interactive env like
  # CI) do we default to Y.
  if [[ -r /dev/tty ]]; then
    read -r answer < /dev/tty
  else
    answer="Y"
    say "(no TTY available; proceeding with Y)"
  fi
  case "${answer:-Y}" in
    n|N|no|NO) say "Aborted."; exit 0 ;;
  esac
fi

# ─── 4. download + extract ─────────────────────────────────────

mkdir -p "$ACME_HOME"
asset_url="https://github.com/${ACME_RELEASE_REPO}/releases/download/v${version}/acme-cli-v${version}.tar.gz"
say "Downloading $asset_url..."

if ! (
  set -o pipefail
  curl -fsSL --max-time 60 "$asset_url" | tar -xz -C "$ACME_HOME"
); then
  err "Download or extraction failed."
  err "Check that the release v${version} has the asset 'acme-cli-v${version}.tar.gz' attached."
  exit 1
fi

# Sanity: the bin/acme must exist after extraction
if [[ ! -x "$ACME_HOME/bin/acme" ]]; then
  err "Extraction completed but $ACME_HOME/bin/acme is missing or not executable."
  exit 1
fi

# Stamp version
printf '%s\n' "$version" > "$ACME_HOME/.acme-version"

# ─── 5. PATH integration via install_util.sh ─────────────────

# install_util.sh was just extracted; source it for the helpers
# shellcheck source=lib/install_util.sh
source "$ACME_HOME/lib/install_util.sh"

shell_info=$(detect_shell_rc)
shell_type="${shell_info%%|*}"
rc_file="${shell_info##*|}"

case "$shell_type" in
  zsh|bash)
    result=$(add_to_path_idempotent "$rc_file" "$ACME_HOME/bin")
    if [[ "$result" = "added" ]]; then
      say "✔ Added $ACME_HOME/bin to PATH via $rc_file"
    else
      say "ℹ PATH entry already present in $rc_file"
    fi
    say ""
    say "✔ Installation complete. Open a new terminal or run:"
    say "    source $rc_file"
    say "Then run: acme"
    ;;
  fish)
    say "ℹ Fish shell detected. Please run:"
    say "    fish_add_path $ACME_HOME/bin"
    say ""
    say "✔ Installation complete. Then run: acme"
    ;;
  *)
    say "⚠ Could not auto-detect your shell."
    say "  Please add the following to your shell's startup file:"
    say "    export PATH=\"$ACME_HOME/bin:\$PATH\""
    say ""
    say "✔ Installation complete. Then run: acme"
    ;;
esac
