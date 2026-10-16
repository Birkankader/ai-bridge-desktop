#!/usr/bin/env bash
# commands/version.sh — `acme version`: show installed acme, cached runtimes, and
# the running backend version.
#
# Requires runtime.sh (runtime_list_cached), port/* (get_backend_version_via_port),
# i18n.sh. Reads ACME_ROOT/.acme-version for the installed cli version.

# Returns the installed cli version (or "dev" when not stamped).
acme_self_version() {
  if [[ -f "$ACME_ROOT/.acme-version" ]]; then
    cat "$ACME_ROOT/.acme-version"
  else
    printf 'dev'
  fi
}

cmd_version_help() {
  printf '%s\n\n' "$(t help_version_header)"
  printf '%b\n' "$(t help_version_body)"
}

cmd_version() {
  case "${1:-}" in
    -h|--help) cmd_version_help; return 0 ;;
  esac

  printf '%s\n' "$(t version_acme "$(acme_self_version)")"

  local cached
  cached=$(runtime_list_cached | paste -sd ', ' -)
  if [[ -n "$cached" ]]; then
    printf '%s\n' "$(t version_runtime_cached "$cached")"
  else
    printf '%s\n' "$(t version_runtime_none)"
  fi

  local backend_ver
  if backend_ver=$(get_backend_version_via_port 2>/dev/null); then
    printf '%s\n' "$(t version_backend_running "$backend_ver")"
  else
    printf '%s\n' "$(t version_backend_none)"
  fi
}
