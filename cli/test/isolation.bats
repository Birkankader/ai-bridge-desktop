#!/usr/bin/env bats
load 'helpers/common'

setup() {
  isolate_env
  source "$CLI_BIN/acme"
  export ACME_LANG=en
  load_locale en
  mock_cmd_with_logic curl 'exit 7'
  mock_cmd_with_logic lsof 'exit 1'
  _kill_pid() { printf '%s\n' "$*" >> "$BATS_TEST_TMPDIR/signals"; }
}

@test "backend identity rejects generic and Swttch runtime commands" {
  run _is_backend_command 'node /another-app/backend.mjs'
  [ "$status" -ne 0 ]
  run _is_backend_command 'node /home/u/.claude-code-gui/runtimes/0.30.1/backend.mjs'
  [ "$status" -ne 0 ]
  run _is_backend_command 'node /cache/plugins/claude-code-gui/0.30.1/backend/backend.mjs'
  [ "$status" -ne 0 ]
}

@test "backend identity recognizes isolated installed Acme runtime paths" {
  run _is_backend_command 'node /cache/plugins/claude-code-for-acme/0.31.1/backend/backend.mjs'
  [ "$status" -eq 0 ]
  run _is_backend_command 'node /home/u/.claude-code-for-acme/runtimes/0.31.1/backend.mjs'
  [ "$status" -eq 0 ]
}

@test "version-only and Swttch responses never identify our backend" {
  curl() { printf '%s' '{"version":"0.31.1"}'; }
  run get_backend_version_via_port
  [ "$status" -ne 0 ]
  curl() { printf '%s' '{"version":"0.31.1","appId":"com.github.yhk1038.claude-code-gui"}'; }
  run get_backend_version_via_port
  [ "$status" -ne 0 ]
  curl() { printf '%s' '{"version":"0.31.1","appId":"com.birkankader.claude-code-for-acme"}'; }
  run get_backend_version_via_port
  [ "$status" -eq 0 ]
  [ "$output" = '0.31.1' ]
}

@test "stop port refuses Swttch even when its entry is named backend.mjs" {
  ps_snapshot() { printf '901\t1\tnode /home/u/.claude-code-gui/runtimes/0.30.1/backend.mjs\n'; }
  find_pids_on_port() { printf '901\n'; }
  run cmd_stop --port 19845 --force
  [ "$status" -ne 0 ]
  [ ! -e "$BATS_TEST_TMPDIR/signals" ]
}

@test "explicit foreign PID cannot be killed by acme stop force" {
  ps_snapshot() { printf '901\t1\tnode /another-app/backend.mjs\n'; }
  run cmd_stop 901 --force <<< 'y'
  [ "$status" -ne 0 ]
  [ ! -e "$BATS_TEST_TMPDIR/signals" ]
}

@test "port reclamation refuses foreign listeners without sending signals" {
  ps_snapshot() { printf '901\t1\tnode /another-app/backend.mjs\n'; }
  find_pids_on_port() { printf '901\n'; }
  run graceful_kill_port 0
  [ "$status" -ne 0 ]
  [ ! -e "$BATS_TEST_TMPDIR/signals" ]
}

@test "listener discovery never includes processes merely connected to the port" {
  mock_cmd_with_logic lsof '
    [[ "$*" == *"-sTCP:LISTEN"* ]] || { printf "777\n"; exit 0; }
    printf "901\n"
  '
  run find_pids_on_port 19846
  [ "$output" = '901' ]
}

@test "entry arguments and traversal cannot impersonate an owned runtime" {
  run _is_backend_command 'node /another-app/app.js /home/u/.claude-code-for-acme/runtimes/0.31.1/backend.mjs'
  [ "$status" -ne 0 ]
  run _is_backend_command 'node /home/u/.claude-code-for-acme/runtimes/../../other/backend.mjs'
  [ "$status" -ne 0 ]
  run _is_backend_command 'node -e code /home/u/.claude-code-for-acme/runtimes/0.31.1/backend.mjs'
  [ "$status" -ne 0 ]
}

@test "custom configured CLI home is an explicit owned runtime scope" {
  export ACME_HOME="$BATS_TEST_TMPDIR/custom-home"
  run _is_backend_command "node $ACME_HOME/runtimes/0.31.1/backend.mjs"
  [ "$status" -eq 0 ]
}

@test "relative dev entries require a matching HTTP application identity" {
  ps_snapshot() { printf '901\t1\tnode --import tsx/esm src/server.ts\n'; }
  port_for_tree() { printf '19846'; }
  curl() { printf '%s' '{"version":"0.31.1"}'; }
  run list_backend_roots
  [ -z "$output" ]
  curl() { printf '%s' '{"version":"0.31.1","appId":"com.birkankader.claude-code-for-acme"}'; }
  run list_backend_roots
  [ "$output" = 901 ]
}

@test "reclamation never escalates to a new listener replacing our process" {
  ps_snapshot() {
    printf '901\t1\tnode /home/u/.claude-code-for-acme/runtimes/0.31.1/backend.mjs\n'
    printf '902\t1\tnode /home/u/.claude-code-gui/runtimes/0.30.1/backend.mjs\n'
  }
  find_pids_on_port() {
    if [[ -e "$BATS_TEST_TMPDIR/signals" ]]; then printf '902\n'; else printf '901\n'; fi
  }
  run graceful_kill_port 0
  [ "$status" -ne 0 ]
  [ "$(cat "$BATS_TEST_TMPDIR/signals")" = '-TERM 901' ]
}

@test "reclamation refuses PID reuse when the command changes" {
  ps_snapshot() {
    if [[ -e "$BATS_TEST_TMPDIR/signals" ]]; then
      printf '901\t1\tnode /another-app/backend.mjs\n'
    else
      printf '901\t1\tnode /home/u/.claude-code-for-acme/runtimes/0.31.1/backend.mjs\n'
    fi
  }
  find_pids_on_port() { printf '901\n'; }
  run graceful_kill_port 0
  [ "$status" -ne 0 ]
  [ "$(cat "$BATS_TEST_TMPDIR/signals")" = '-TERM 901' ]
}

@test "mixed owned and foreign listeners are rejected before any signal" {
  ps_snapshot() {
    printf '901\t1\tnode /home/u/.claude-code-for-acme/runtimes/0.31.1/backend.mjs\n'
    printf '902\t1\tnode /another-app/backend.mjs\n'
  }
  find_pids_on_port() { printf '901\n902\n'; }
  run graceful_kill_port 0
  [ "$status" -ne 0 ]
  [ ! -e "$BATS_TEST_TMPDIR/signals" ]
}

@test "update leaves the cache intact when a foreign listener cannot be stopped" {
  fetch_latest_release_tag() { printf v0.31.1; }
  graceful_kill_port() { return 1; }
  _ensure_runtime_and_spawn() { touch "$BATS_TEST_TMPDIR/spawned"; }
  local cache
  cache=$(runtime_cache_dir 0.31.1)
  mkdir -p "$cache"
  touch "$cache/preserved"
  run cmd_update
  [ "$status" -ne 0 ]
  [ -e "$cache/preserved" ]
  [ ! -e "$BATS_TEST_TMPDIR/spawned" ]
}

@test "run update aborts when the listener changes before restart" {
  port_status() { printf ours; }
  get_backend_version_via_port() { printf 0.31.0; }
  fetch_latest_release_tag() { printf v0.31.1; }
  graceful_kill_port() { return 1; }
  _ensure_runtime_and_spawn() { touch "$BATS_TEST_TMPDIR/spawned"; }
  run cmd_run <<< 'y'
  [ "$status" -ne 0 ]
  [ ! -e "$BATS_TEST_TMPDIR/spawned" ]
}

@test "an unconfigured release repository makes no network requests" {
  export ACME_RELEASE_REPO=''
  curl() { touch "$BATS_TEST_TMPDIR/network"; return 1; }
  run fetch_latest_release_tag
  [ "$status" -ne 0 ]
  run runtime_download 0.31.1
  [ "$status" -ne 0 ]
  [ ! -e "$BATS_TEST_TMPDIR/network" ]
}

@test "auth secret path is isolated even with a shared XDG config root" {
  export XDG_CONFIG_HOME="$BATS_TEST_TMPDIR/shared-config"
  mkdir -p "$XDG_CONFIG_HOME"
  printf 'other-application-secret' > "$XDG_CONFIG_HOME/auth-secret"
  run _acme_auth_secret_file
  [ "$output" = "$HOME/.claude-code-for-acme/auth-secret" ]
  [ "$(cat "$XDG_CONFIG_HOME/auth-secret")" = other-application-secret ]
}

@test "run uses a locally cached runtime without a release repository or network" {
  export ACME_RELEASE_REPO=''
  port_status() { printf free; }
  get_backend_version_via_port() { return 1; }
  curl() { touch "$BATS_TEST_TMPDIR/network"; return 1; }
  _spawn_backend_and_open_browser() { printf '%s' "$1" > "$BATS_TEST_TMPDIR/spawned"; }
  local cache
  cache=$(runtime_cache_dir 0.31.1)
  mkdir -p "$cache/webview"
  touch "$cache/backend.mjs" "$cache/account-cli.mjs"
  run cmd_run
  [ "$status" -eq 0 ]
  [ "$(cat "$BATS_TEST_TMPDIR/spawned")" = "$cache" ]
  [ ! -e "$BATS_TEST_TMPDIR/network" ]
}

@test "watcher promotion never treats script arguments or shell mentions as a runner" {
  run _is_dev_runner_command 'node /another-app/app.js --watch'
  [ "$status" -ne 0 ]
  run _is_dev_runner_command 'bash -c echo nodemon'
  [ "$status" -ne 0 ]
  run _is_dev_runner_command 'node /another-app/app.js npm run dev'
  [ "$status" -ne 0 ]
}
