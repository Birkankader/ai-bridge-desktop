#!/usr/bin/env bash
# backend-detect/predicates.sh — command-shape predicates that recognize a
# backend invocation. Sourced by backend-detect/index.sh.

: "${AI_BRIDGE_BACKEND_MARKER:=backend.mjs}"
# Dev entry: the TypeScript source the backend boots from under tsx/--watch.
: "${AI_BRIDGE_DEV_ENTRY:=server.ts}"

# 0 if the executable (first token) of <command> is node / nodejs / a path
# ending in node. Shared by the prod and dev candidate predicates so they apply
# the same "node actually runs this" strictness.
_exe_is_node() {
  local cmd=$1
  local exe=${cmd%%[[:space:]]*}
  local exe_base=${exe##*/}
  case "$exe_base" in
    node|nodejs|node[0-9]*) return 0 ;;
    *) return 1 ;;
  esac
}

# Return the script Node actually executes, never an arbitrary script argument.
# Unknown options with separate values fail closed; no eval or shell expansion.
_node_entry_path() (
  _exe_is_node "$1" || return 1
  set -f
  local cmd=$1 token skip=1 takes_value=0
  for token in $cmd; do
    if (( skip )); then skip=0; continue; fi
    if (( takes_value )); then takes_value=0; continue; fi
    case "$token" in
      -e|--eval|-p|--print|-e?*|-p?*|--eval=*|--print=*) return 1 ;;
      --import|--require|-r|--loader|--experimental-loader|--inspect-port) takes_value=1 ;;
      --) ;;
      -*) ;;
      *) printf '%s' "$token"; return 0 ;;
    esac
  done
  return 1
)

_cmd_has_entry_token() {
  local entry
  entry=$(_node_entry_path "$1") || return 1
  [[ "${entry##*/}" == "$2" ]]
}

# Ownership comes from the independent installed runtime namespace, not the
# shared upstream filename. A custom CLI/project home is explicit scope.
_is_backend_command() {
  local entry
  entry=$(_node_entry_path "$1") || return 1
  [[ "${entry##*/}" == "$AI_BRIDGE_BACKEND_MARKER" ]] || return 1
  case "$entry" in
    */../*|*/./*) return 1 ;;
    */.ai-bridge/runtimes/*/backend.mjs|*/plugins/ai-bridge/*/backend/backend.mjs) return 0 ;;
  esac
  if [[ -n "${AI_BRIDGE_HOME:-}" && "$entry" == "$AI_BRIDGE_HOME"/runtimes/*/backend.mjs ]]; then return 0; fi
  [[ -n "${AI_BRIDGE_PROJECT_ROOT:-}" && "$entry" == "$AI_BRIDGE_PROJECT_ROOT/backend/dist/backend.mjs" ]]
}

# Relative/unscoped dev entries must instead prove their appId over HTTP.
_is_dev_server_command() {
  local entry
  entry=$(_node_entry_path "$1") || return 1
  [[ -n "${AI_BRIDGE_PROJECT_ROOT:-}" && "$entry" == "$AI_BRIDGE_PROJECT_ROOT/backend/src/server.ts" ]]
}

# Promote only actual watcher/package-manager executables. A script argument
# containing --watch, nodemon, or npm does not make its parent a supervisor.
_is_dev_runner_command() {
  local cmd=$1 entry prefix exe
  exe=${cmd%%[[:space:]]*}
  if _exe_is_node "$cmd"; then
    entry=$(_node_entry_path "$cmd") || return 1
    prefix=${cmd%%"$entry"*}
    case "${entry##*/}" in
      "$AI_BRIDGE_DEV_ENTRY"|"$AI_BRIDGE_BACKEND_MARKER")
        case " $prefix " in *" --watch "*|*" --watch="*) return 0 ;; esac ;;
    esac
    exe=$entry
  fi
  case "${exe##*/}" in
    nodemon|nodemon.js) return 0 ;;
    pnpm|pnpm.cjs|npm|npm-cli.js|yarn|yarn.js|yarn.cjs)
      case " $cmd " in *" dev "*) return 0 ;; esac ;;
  esac
  return 1
}

# 0 if <command> is any backend entry we recognize — production (backend.mjs)
# or dev (server.ts under node). The unit of "candidate" for root discovery.
_is_backend_entry_command() {
  local cmd=$1
  _is_backend_command "$cmd" && return 0
  _is_dev_server_command "$cmd" && return 0
  return 1
}
