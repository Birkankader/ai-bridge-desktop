#!/usr/bin/env bash
# port/discover.sh — find which PIDs listen on a port (reverse: port → pids).
# Sourced by port/index.sh.

# Return first PID listening on AI_BRIDGE_PORT (or nonzero if none).
# Uses lsof on unix; falls back to netstat on systems without lsof.
find_pid_on_port() {
  local pids
  pids=$(find_pids_on_port) || return 1
  printf '%s' "${pids%%$'\n'*}"
}

# Return EVERY PID listening on <port> (default AI_BRIDGE_PORT), one per line.
# Unlike find_pid_on_port (kept for callers that want just one), this surfaces
# all holders — a single backend can have multiple listening fds, and stale
# foreign processes may coexist. Returns nonzero (and prints nothing) if none.
find_pids_on_port() {
  local port=${1:-$AI_BRIDGE_PORT}
  local raw
  if command -v lsof >/dev/null 2>&1; then
    raw=$(lsof -nP -tiTCP:"${port}" -sTCP:LISTEN 2>/dev/null) || return 1
  elif command -v netstat >/dev/null 2>&1; then
    raw=$(netstat -anp 2>/dev/null | awk -v p=":${port}" '$4 ~ (p "$") && $6 == "LISTEN" {print $7}' | sed 's|/.*||' | grep -E '^[0-9]+$')
  else
    return 1
  fi

  [[ -n "$raw" ]] || return 1

  local pid found=0 seen=" "
  while IFS= read -r pid; do
    [[ "$pid" =~ ^[0-9]+$ ]] || continue
    case "$seen" in
      *" $pid "*) continue ;;  # dedupe
    esac
    seen="$seen$pid "
    printf '%s\n' "$pid"
    found=1
  done <<< "$raw"

  (( found )) && return 0 || return 1
}
