#!/usr/bin/env bash
# uninstall.sh — remove the ai-bridge launcher from the user's system.
#
# Usage: uninstall.sh [--purge]
#
# What it does:
#   1. Removes the PATH marker block from common shell rc files.
#   2. Removes what the launcher put in AI_BRIDGE_HOME: the files install.sh
#      extracts (bin/ai-bridge, lib/, commands/, locales/, uninstall.sh), the
#      .ai-bridge-version stamp and the runtimes/ cache. Everything else there is
#      AI Bridge user data shared with the JetBrains plugin (accounts, settings,
#      projects, logs, cloudflared that older releases put in bin/, ...) and stays; the directory itself
#      goes only once it is empty.
#
#   --purge  Delete AI_BRIDGE_HOME and everything in it, user data included.
#            Asks first on stdin; any answer but y/yes aborts.
#
# Env overrides:
#   AI_BRIDGE_HOME — installation root (default: ~/.ai-bridge)

set -euo pipefail

AI_BRIDGE_HOME="${AI_BRIDGE_HOME:-$HOME/.ai-bridge}"

say() { printf '%s\n' "$*"; }
usage() { say "Usage: uninstall.sh [--purge]"; }

# Source helpers from the installation if available (preferred path).
if [[ -r "$AI_BRIDGE_HOME/lib/install_util.sh" ]]; then
  # shellcheck source=lib/install_util.sh
  source "$AI_BRIDGE_HOME/lib/install_util.sh"
else
  # Inline fallback (installation may be partial). Keep in sync with install_util.sh.
  AI_BRIDGE_PATH_MARKER_BEGIN="# ai-bridge (ai-bridge) ↓ DO NOT EDIT"
  AI_BRIDGE_PATH_MARKER_END="# ai-bridge (ai-bridge) ↑"
  remove_path_block() {
    local rc_file=$1
    [[ -f "$rc_file" ]] || return 0
    if ! grep -qF "$AI_BRIDGE_PATH_MARKER_BEGIN" "$rc_file" 2>/dev/null; then
      return 0
    fi
    local tmp; tmp=$(mktemp)
    awk -v begin="$AI_BRIDGE_PATH_MARKER_BEGIN" -v end="$AI_BRIDGE_PATH_MARKER_END" '
      $0 == begin { skip=1; next }
      $0 == end   { skip=0; next }
      !skip       { print }
    ' "$rc_file" > "$tmp"
    mv "$tmp" "$rc_file"
  }
fi

# --purge deletes data the JetBrains plugin shares, so it needs an explicit yes.
confirm_purge() {
  say "WARNING: --purge deletes $AI_BRIDGE_HOME and everything in it, including the AI Bridge"
  say "data stored there: saved Claude accounts, settings, projects, scheduled messages, notes,"
  say "harnesses and logs. The JetBrains plugin uses the same data. This cannot be undone."
  printf 'Delete %s? (y/N): ' "$AI_BRIDGE_HOME"
  local answer=""
  read -r answer || say ""
  case "$answer" in
    y|Y|yes|YES) return 0 ;;
    *) return 1 ;;
  esac
}

# bin/ is shared (releases before the tunnel was removed installed cloudflared
# there), so it and
# AI_BRIDGE_HOME go only when nothing else is left in them.
remove_launcher_files() {
  local dir
  for dir in lib commands locales runtimes; do
    rm -rf "${AI_BRIDGE_HOME:?}/$dir"
  done
  rm -f "$AI_BRIDGE_HOME/bin/ai-bridge" "$AI_BRIDGE_HOME/.ai-bridge-version" "$AI_BRIDGE_HOME/uninstall.sh"
  rmdir "$AI_BRIDGE_HOME/bin" "$AI_BRIDGE_HOME" 2>/dev/null || true
}

main() {
  local purge=0 arg
  for arg in "$@"; do
    case "$arg" in
      --purge) purge=1 ;;
      -h|--help) usage; return 0 ;;
      *) say "Unknown option: $arg" >&2; usage >&2; return 2 ;;
    esac
  done

  if [[ ! -d "$AI_BRIDGE_HOME" ]]; then
    say "Nothing to uninstall: $AI_BRIDGE_HOME does not exist."
    return 0
  fi
  local target; target=$(cd "$AI_BRIDGE_HOME" && pwd -P)
  if [[ "$target" == / || "$target" == "$(cd "$HOME" && pwd -P)" ]]; then
    say "Refusing to uninstall from $AI_BRIDGE_HOME: AI_BRIDGE_HOME must not be / or your home directory." >&2
    return 1
  fi
  if (( purge )) && ! confirm_purge; then
    say "Aborted. Nothing was removed."
    return 1
  fi

  # Strip PATH block from every rc we might have touched.
  # We don't know which one we used originally, so try all common ones.
  local rc
  for rc in "$HOME/.zshrc" "$HOME/.bashrc" "$HOME/.bash_profile" "$HOME/.profile"; do
    if [[ -f "$rc" ]] && grep -qF 'ai-bridge (ai-bridge)' "$rc" 2>/dev/null; then
      remove_path_block "$rc"
      say "Removed PATH entry from $rc"
    fi
  done

  if (( purge )); then
    say "Removing $AI_BRIDGE_HOME..."
    rm -rf "$AI_BRIDGE_HOME"
  else
    say "Removing the ai-bridge launcher from $AI_BRIDGE_HOME..."
    remove_launcher_files
  fi

  say ""
  say "✔ Uninstall complete. You may close any open ai-bridge sessions."
  say "  (Open a new terminal to refresh PATH.)"
  if [[ -d "$AI_BRIDGE_HOME" ]]; then
    say ""
    say "Kept your AI Bridge data in $AI_BRIDGE_HOME (saved accounts, settings, projects, logs)."
    say "The JetBrains plugin uses it too. Delete that folder yourself if you no longer need it."
  fi
}

# One line, so bash has read all of it before main deletes this file.
main "$@"; exit
