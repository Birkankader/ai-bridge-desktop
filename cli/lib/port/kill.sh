#!/usr/bin/env bash
# Terminate only verified AI Bridge listeners, never reclaim other applications.
_kill_pid() { kill "$@"; }

# Verify all holders before sending any signal. Retain their original commands
# so a replacement listener cannot receive escalation.
graceful_kill_port() {
  local timeout=${1:-3} pids pid snap current_snap current_pids original current
  local initial_ids=" "
  pids=$(find_pids_on_port) || return 0
  snap=$(ps_snapshot) || return 1
  while IFS= read -r pid; do
    [[ -n "$pid" ]] || continue
    is_our_backend "$pid" "$snap" || return 1
    initial_ids="$initial_ids$pid "
  done <<< "$pids"

  while IFS= read -r pid; do
    [[ -n "$pid" ]] || continue
    current_snap=$(ps_snapshot) || return 1
    original=$(_command_for_pid "$pid" "$snap") || return 1
    current=$(_command_for_pid "$pid" "$current_snap") || continue
    [[ "$original" == "$current" ]] || return 1
    _kill_pid -TERM "$pid" 2>/dev/null || true
  done <<< "$pids"

  local waited=0
  while (( waited < timeout )); do
    if ! find_pids_on_port >/dev/null 2>&1; then return 0; fi
    sleep 1
    waited=$(( waited + 1 ))
  done

  current_pids=$(find_pids_on_port) || return 0
  current_snap=$(ps_snapshot) || return 1
  while IFS= read -r pid; do
    [[ -n "$pid" ]] || continue
    case "$initial_ids" in *" $pid "*) ;; *) return 1 ;; esac
    original=$(_command_for_pid "$pid" "$snap") || return 1
    current=$(_command_for_pid "$pid" "$current_snap") || continue
    [[ "$original" == "$current" ]] || return 1
  done <<< "$current_pids"
  while IFS= read -r pid; do
    [[ -n "$pid" ]] && _kill_pid -KILL "$pid" 2>/dev/null || true
  done <<< "$current_pids"
  return 0
}
