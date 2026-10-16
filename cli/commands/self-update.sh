#!/usr/bin/env bash
# commands/self-update.sh — `ai-bridge self-update`: re-run the install script to
# update ai-bridge itself.

cmd_self_update_help() {
  printf '%s\n\n' "$(t help_self_update_header)"
  printf '%b\n' "$(t help_self_update_body)"
}

cmd_self_update() {
  case "${1:-}" in
    -h|--help) cmd_self_update_help; return 0 ;;
  esac

  if [[ -z "${AI_BRIDGE_RELEASE_REPO:-}" ]]; then
    printf '%s\n' 'Automatic launcher updates are unavailable. Install a local AI Bridge build.' >&2
    return 1
  fi
  local url="https://raw.githubusercontent.com/${AI_BRIDGE_RELEASE_REPO:-}/main/cli/install.sh"
  curl -fsSL "$url" | bash
}
