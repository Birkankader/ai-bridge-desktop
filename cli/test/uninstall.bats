#!/usr/bin/env bats
# Tests for cli/uninstall.sh — `ai-bridge uninstall` removes the launcher and
# keeps the AI Bridge user data that shares AI_BRIDGE_HOME (root CLAUDE.md,
# "User Data Directory"); only --purge deletes the whole directory.
# Every test runs on a fake HOME (isolate_env) with its own AI_BRIDGE_HOME.

load 'helpers/common'

# Paths from the root CLAUDE.md "User Data Directory" table that the backend
# and the plugin write under ~/.ai-bridge. bin/cloudflared, which older releases
# installed, shares bin/ with the launcher.
USER_DATA_FILES=(
  settings.js accounts.json accounts/acct-1.json projects.json
  scheduled-messages.json conversation-annotations.json profile.json
  auth-secret .legacy-data-imported bin/cloudflared
  harnesses/codex/harness.json harness-sessions/s1.json
  context-limits/global.json task-limits/global.json logs/backend.log
  cli-registry/1234.json win-job-cache/helper.exe mcp/agent.json
)

setup() {
  isolate_env
  export AI_BRIDGE_HOME="$HOME/.ai-bridge"
  fake_install
}

# Lay out AI_BRIDGE_HOME the way install.sh (the cli tarball, the version stamp,
# the PATH block) and lib/runtime.sh (a cached runtime) leave it.
fake_install() {
  mkdir -p "$AI_BRIDGE_HOME/runtimes/0.40.0/webview"
  cp -R "$CLI_BIN" "$CLI_LIB" "$CLI_COMMANDS" "$CLI_LOCALES" "$CLI_ROOT/uninstall.sh" "$AI_BRIDGE_HOME/"
  printf '0.40.0\n' > "$AI_BRIDGE_HOME/.ai-bridge-version"
  : > "$AI_BRIDGE_HOME/runtimes/0.40.0/backend.mjs"
  : > "$AI_BRIDGE_HOME/runtimes/0.40.0/account-cli.mjs"
  printf 'export EDITOR=vi\n' > "$HOME/.bashrc"
  # shellcheck source=../lib/install_util.sh
  source "$CLI_LIB/install_util.sh"
  add_to_path_idempotent "$HOME/.bashrc" "$AI_BRIDGE_HOME/bin" >/dev/null
}

add_user_data() {
  local f
  for f in "${USER_DATA_FILES[@]}"; do
    mkdir -p "$(dirname "$AI_BRIDGE_HOME/$f")"
    printf 'user data %s\n' "$f" > "$AI_BRIDGE_HOME/$f"
  done
}

# Run the installed copy, as `ai-bridge uninstall` does.
run_uninstall() {
  run bash "$AI_BRIDGE_HOME/uninstall.sh" "$@"
}

refute_path_block() {
  if grep -qF 'ai-bridge (ai-bridge)' "$HOME/.bashrc"; then
    echo "PATH block still in .bashrc"; return 1
  fi
}

assert_launcher_present() {
  [ -f "$AI_BRIDGE_HOME/bin/ai-bridge" ]
  [ -d "$AI_BRIDGE_HOME/lib" ]
  [ -d "$AI_BRIDGE_HOME/runtimes/0.40.0" ]
  grep -qF "$AI_BRIDGE_PATH_MARKER_BEGIN" "$HOME/.bashrc"
}

# ─── default: launcher goes, user data stays ──────────────────

@test "uninstall: keeps every user-data path, including accounts.json and settings.js" {
  add_user_data
  run_uninstall < /dev/null
  [ "$status" -eq 0 ]
  local f
  for f in "${USER_DATA_FILES[@]}"; do
    [ "$(cat "$AI_BRIDGE_HOME/$f")" = "user data $f" ] || { echo "lost: $f"; return 1; }
  done
  [[ "$output" == *"Kept your AI Bridge data in $AI_BRIDGE_HOME"* ]]
}

@test "uninstall: removes the launcher files, the runtime cache and the version stamp" {
  add_user_data
  run_uninstall < /dev/null
  [ "$status" -eq 0 ]
  local p
  for p in bin/ai-bridge lib commands locales uninstall.sh .ai-bridge-version runtimes; do
    [ ! -e "$AI_BRIDGE_HOME/$p" ] || { echo "left behind: $p"; return 1; }
  done
}

@test "uninstall: strips the PATH block and keeps the rest of the rc file" {
  run_uninstall < /dev/null
  [ "$status" -eq 0 ]
  refute_path_block
  grep -qx 'export EDITOR=vi' "$HOME/.bashrc"
  [[ "$output" == *"Removed PATH entry from $HOME/.bashrc"* ]]
}

@test "uninstall: without user data, AI_BRIDGE_HOME itself is removed" {
  run_uninstall < /dev/null
  [ "$status" -eq 0 ]
  [ ! -e "$AI_BRIDGE_HOME" ]
  [[ "$output" != *"Kept your AI Bridge data"* ]]
}

@test "uninstall: nothing to do when AI_BRIDGE_HOME does not exist" {
  rm -rf "$AI_BRIDGE_HOME"
  run bash "$CLI_ROOT/uninstall.sh" < /dev/null
  [ "$status" -eq 0 ]
  [[ "$output" == *"Nothing to uninstall"* ]]
}

@test "uninstall: rejects an unknown option and removes nothing" {
  run_uninstall --everything < /dev/null
  [ "$status" -eq 2 ]
  [[ "$output" == *"Usage: uninstall.sh [--purge]"* ]]
  assert_launcher_present
}

@test "uninstall: refuses an AI_BRIDGE_HOME that is the home directory" {
  mkdir -p "$HOME/lib"
  run env AI_BRIDGE_HOME="$HOME" bash "$CLI_ROOT/uninstall.sh" < /dev/null
  [ "$status" -eq 1 ]
  [[ "$output" == *"Refusing"* ]]
  [ -d "$HOME/lib" ]
}

# ─── --purge: opt-in full wipe ────────────────────────────────

@test "uninstall --purge: after a yes, removes AI_BRIDGE_HOME with all user data" {
  add_user_data
  run_uninstall --purge <<< "y"
  [ "$status" -eq 0 ]
  [[ "$output" == *"WARNING"* ]]
  [[ "$output" == *"saved Claude accounts"* ]]
  [ ! -e "$AI_BRIDGE_HOME" ]
  refute_path_block
}

@test "uninstall --purge: anything but yes aborts and removes nothing" {
  add_user_data
  run_uninstall --purge <<< "n"
  [ "$status" -eq 1 ]
  [[ "$output" == *"Aborted. Nothing was removed."* ]]
  [ -f "$AI_BRIDGE_HOME/accounts.json" ]
  assert_launcher_present
}

@test "uninstall --purge: no answer on stdin aborts" {
  add_user_data
  run_uninstall --purge < /dev/null
  [ "$status" -eq 1 ]
  [ -f "$AI_BRIDGE_HOME/accounts.json" ]
  assert_launcher_present
}

# ─── `ai-bridge uninstall` hands its arguments to the script ──

@test "ai-bridge uninstall: default run keeps user data" {
  add_user_data
  run env AI_BRIDGE_LANG=en bash "$AI_BRIDGE_HOME/bin/ai-bridge" uninstall < /dev/null
  [ "$status" -eq 0 ]
  [ -f "$AI_BRIDGE_HOME/accounts.json" ]
  [ ! -e "$AI_BRIDGE_HOME/bin/ai-bridge" ]
}

@test "ai-bridge uninstall --purge: passes the flag through" {
  add_user_data
  run env AI_BRIDGE_LANG=en bash "$AI_BRIDGE_HOME/bin/ai-bridge" uninstall --purge <<< "yes"
  [ "$status" -eq 0 ]
  [ ! -e "$AI_BRIDGE_HOME" ]
}

@test "ai-bridge uninstall -h: documents --purge" {
  run env AI_BRIDGE_LANG=en bash "$CLI_BIN/ai-bridge" uninstall -h
  [ "$status" -eq 0 ]
  [[ "$output" == *"--purge"* ]]
}
