#!/usr/bin/env bash
# commands/help.sh — `acme help`: print the top-level usage summary.
# Description columns are aligned to the longest command part
# ("acme help, -h, --help"), so the table reads cleanly.

cmd_help() {
  t usage_header
  printf '\n\n'
  cat <<EOF
  acme                  Run (default). Check port, compare versions, spawn backend, open browser.
  acme run              Same as default. Use -h for details.
  acme list, ls         Show the backend process tree (PIDs, ports, source labels).
  acme account, acct    Manage saved Claude accounts (list/use/current/save/rm).
  acme update           Force-update runtime to the latest release.
  acme stop             Stop the backend on port 19846, descendants included.
  acme version, -v      Show installed acme, cached runtimes, and running backend.
  acme doctor           Diagnose environment (node, PATH, cache, port).
  acme self-update      Re-run the install script to update acme itself.
  acme uninstall        Remove acme from this machine.
  acme help, -h, --help Show this message.

  Run 'acme <command> -h' for details on any command.
EOF
}
