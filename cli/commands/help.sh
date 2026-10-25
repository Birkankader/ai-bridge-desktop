#!/usr/bin/env bash
# commands/help.sh — `ai-bridge help`: print the top-level usage summary.
# Description columns are aligned to the longest command part
# ("ai-bridge help, -h, --help"), so the table reads cleanly.

cmd_help() {
  t usage_header
  printf '\n\n'
  cat <<EOF
  ai-bridge                  Run (default). Check port, compare versions, spawn backend, open browser.
  ai-bridge run              Same as default. Use -h for details.
  ai-bridge list, ls         Show the backend process tree (PIDs, ports, source labels).
  ai-bridge account, acct    Manage saved Claude accounts (list/use/current/save/rm).
  ai-bridge update           Force-update runtime to the latest release.
  ai-bridge stop             Stop the backend on port 19846, descendants included.
  ai-bridge version, -v      Show installed ai-bridge, cached runtimes, and running backend.
  ai-bridge doctor           Diagnose environment (node, PATH, cache, port).
  ai-bridge self-update      Re-run the install script to update ai-bridge itself.
  ai-bridge uninstall        Remove ai-bridge, keeping your data (--purge deletes it too).
  ai-bridge help, -h, --help Show this message.

  Run 'ai-bridge <command> -h' for details on any command.
EOF
}
