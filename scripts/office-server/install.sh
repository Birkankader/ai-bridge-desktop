#!/usr/bin/env bash
# install-office-server.sh: install, update or remove the AI Bridge office server for the user who runs
# it, without root. The office server is what the app's Office page talks to (docs/desktop/OFFICE.md,
# "Installing the server").
#
#   curl -fsSL https://github.com/Birkankader/ai-bridge-releases/releases/download/office-server/install-office-server.sh | bash
#
# Options go after `bash -s --`, for example `... | bash -s -- --port 7500`; --help lists them.
#
# The copy published as install-office-server.sh names the version it installs in OFFICE_VERSION below:
# `bash ./scripts/build.sh office-server-release` writes it there. This copy in the repository
# (scripts/office-server/install.sh) names none, so it needs --version or --from.
#
# Everything it makes is in one folder the user owns (~/ai-bridge-office unless --dir says otherwise),
# apart from two lines in the user's crontab and the file that remembers the folder
# (~/.config/ai-bridge-office/location):
#   bin/ai-bridge-office-server            the server, a static Linux x86-64 program
#   bin/ai-bridge-office-server.previous   the one the last update replaced
#   office.env                             the server's settings, KEY=VALUE lines without quotes
#   admin-password                         the admin pages' password, made once; the server keeps only its
#                                          salted hash here (a password written into it by hand is
#                                          replaced by its hash at the next start)
#   data/office.json                       the office itself (wallets, desks, looks); never written here
#   office-server.sh                       start, stop, restart, status, log, and the crontab's watchdog
#   office-server.log, office-server.pid
#
# The whole program is in functions and runs from the last line, so a download that broke off half way
# runs nothing, and nothing in it reads standard input (which is this file when it comes through a pipe).
set -euo pipefail
umask 077

OFFICE_VERSION=""
DEFAULT_BASE_URL="https://github.com/Birkankader/ai-bridge-releases/releases/download"
INSTALLER_URL="$DEFAULT_BASE_URL/office-server/install-office-server.sh"
PROGRAM="ai-bridge-office-server"
DEFAULT_PORT=7420
CRON_MARK="# ai-bridge-office-server"
ENV_HEADER_1="# Settings of the AI Bridge office server: KEY=VALUE lines, without quotes. Running the installer"
ENV_HEADER_2="# again keeps the lines it does not set. After a change: office-server.sh restart"

say() { printf '%s\n' "$*"; }
warn() { printf 'install-office-server: warning: %s\n' "$*" >&2; }
die() { printf 'install-office-server: %s\n' "$*" >&2; exit 1; }

usage() {
  cat <<HELP
AI Bridge office server installer (installs version ${OFFICE_VERSION:-none named in this copy})

Installs the office server for the user who runs it, without root, keeps it running with that user's
crontab, and updates it when run again. Everything it makes is in one folder (~/ai-bridge-office).

  curl -fsSL $INSTALLER_URL | bash
  curl -fsSL $INSTALLER_URL | bash -s -- [options]

Options:
  --port <n>             Port to listen on, 1024 to 65535 (default $DEFAULT_PORT)
  --listen <addr:port>   Address and port, such as 127.0.0.1:$DEFAULT_PORT behind a reverse proxy
                         (default 0.0.0.0:$DEFAULT_PORT: every address of this machine)
  --data <dir>           The folder of office.json. Give the folder of a server you ran before to keep
                         its wallets, desks and looks (default <install folder>/data)
  --price-percent <n>    Every shop price at n percent of the built-in one, 1 to 10000
  --dir <dir>            The install folder (default ~/ai-bridge-office)
  --from <file>          Install this program file instead of downloading it, for a machine that
                         cannot reach github.com; <file>.sha256 beside it is checked when it is there
  --version <x.y.z>      Install this version instead of the installer's own
  --base-url <url>       Download from a mirror that serves <url>/office-server-v<x.y.z>/<file>
  --no-autostart         Add no crontab lines (and remove the ones an earlier run added)
  --uninstall            Stop the server and remove it; the data folder and the admin password stay
  --purge                With --uninstall: remove office.json and the admin password too
  -h, --help             This help

What you set once is kept: running it again without an option keeps the port, the data folder and the
prices it had. Run it again to update; the office's data is never touched.
HELP
}

# ─── The command line ───────────────────────────────────────────────────────

ACTION=install
OPT_DIR=""
OPT_DATA=""
OPT_LISTEN=""
OPT_PORT=""
OPT_PRICE=""
OPT_FROM=""
OPT_VERSION=""
OPT_BASE_URL=""
AUTOSTART=cron
PURGE=0

parse_args() {
  local arg value inline
  while [ $# -gt 0 ]; do
    arg="$1"
    value=""
    inline=0
    case "$arg" in
      --*=*) value="${arg#*=}"; arg="${arg%%=*}"; inline=1 ;;
    esac
    case "$arg" in
      --dir | --data | --listen | --port | --price-percent | --from | --version | --base-url)
        if [ "$inline" = 0 ]; then
          [ $# -ge 2 ] || die "$arg needs a value (see --help)"
          value="$2"
          shift
        fi
        [ -n "$value" ] || die "$arg needs a value (see --help)"
        case "$arg" in
          --dir) OPT_DIR="$value" ;;
          --data) OPT_DATA="$value" ;;
          --listen) OPT_LISTEN="$value" ;;
          --port) OPT_PORT="$value" ;;
          --price-percent) OPT_PRICE="$value" ;;
          --from) OPT_FROM="$value" ;;
          --version) OPT_VERSION="$value" ;;
          --base-url) OPT_BASE_URL="${value%/}" ;;
        esac
        ;;
      --no-autostart) AUTOSTART=none ;;
      --uninstall) ACTION=uninstall ;;
      --purge) PURGE=1 ;;
      -h | --help) ACTION=help ;;
      *) die "unknown option: $1 (see --help)" ;;
    esac
    shift
  done
  if [ "$PURGE" = 1 ] && [ "$ACTION" = install ]; then
    die "--purge goes with --uninstall"
  fi
}

# ─── Checks ─────────────────────────────────────────────────────────────────

check_platform() {
  local system machine
  system="$(uname -s 2>/dev/null || echo unknown)"
  machine="$(uname -m 2>/dev/null || echo unknown)"
  [ "$system" = Linux ] || die "the office server runs on Linux, and this is $system."
  case "$machine" in
    x86_64 | amd64) ;;
    *) die "the office server is built for x86-64 Linux, and this machine is $machine." ;;
  esac
  [ -n "${HOME:-}" ] && [ -d "$HOME" ] || die "HOME is not set to a folder."
}

# A path the crontab, office.env and the control script can hold without quoting trouble.
check_path() { # check_path <what> <path>
  case "$2" in
    *"'"* | *'"'* | *'%'* | *'$'* | *'`'* | *'\'* | *$'\n'* | *$'\r'*)
      die "$1 '$2' holds a character the crontab or the settings file cannot hold (' \" % \$ \` \\ or a line break); choose another." ;;
  esac
}

absolute() { # absolute <path>: the path, from the current folder when it is relative
  case "$1" in
    /*) printf '%s\n' "$1" ;;
    "~") printf '%s\n' "$HOME" ;;
    "~/"*) printf '%s\n' "$HOME/${1#\~/}" ;;
    *) printf '%s\n' "$PWD/$1" ;;
  esac
}

check_listen() { # check_listen <addr:port>
  local host port
  host="${1%:*}"
  port="${1##*:}"
  if [ "$host" = "$1" ] || [ -z "$host" ]; then
    die "--listen takes an address and a port, such as 0.0.0.0:$DEFAULT_PORT; '$1' is not one."
  fi
  check_port "$port"
  case "$host" in
    *[[:space:]]* | *"'"* | *'"'* | *'%'* | *'$'*) die "'$1' is not an address and a port." ;;
  esac
}

check_port() {
  case "$1" in
    '' | *[!0-9]*) die "the port must be a number from 1024 to 65535, not '$1'." ;;
  esac
  if [ "${#1}" -gt 5 ] || [ "$1" -lt 1024 ] || [ "$1" -gt 65535 ]; then
    die "the port must be from 1024 to 65535, not $1: a lower port needs root."
  fi
}

check_price() {
  case "$1" in
    '' | *[!0-9]*) die "--price-percent must be a whole number from 1 to 10000, not '$1'." ;;
  esac
  if [ "${#1}" -gt 5 ] || [ "$1" -lt 1 ] || [ "$1" -gt 10000 ]; then
    die "--price-percent must be from 1 to 10000, not $1."
  fi
}

check_version() {
  case "$1" in
    *[!0-9.]* | .* | *. | *..*) die "'$1' is not a version such as 0.81.0." ;;
  esac
  case "$1" in
    *.*.*.*) die "'$1' is not a version such as 0.81.0." ;;
    *.*.*) ;;
    *) die "'$1' is not a version such as 0.81.0." ;;
  esac
}

# ─── Files ──────────────────────────────────────────────────────────────────

LOCATION_FILE=""
DIR=""
BIN=""
CTL=""
ENV_FILE=""

location_file() {
  printf '%s\n' "${XDG_CONFIG_HOME:-$HOME/.config}/ai-bridge-office/location"
}

# The install folder: --dir, else the one an earlier run remembered, else ~/ai-bridge-office. A second
# folder is refused: one user runs one office server.
resolve_dir() {
  local remembered=""
  LOCATION_FILE="$(location_file)"
  if [ -f "$LOCATION_FILE" ]; then
    remembered="$(head -n 1 "$LOCATION_FILE" 2>/dev/null || true)"
    if [ -n "$remembered" ] && [ ! -f "$remembered/office-server.sh" ]; then
      remembered=""
    fi
  fi
  if [ -n "$OPT_DIR" ]; then
    DIR="$(absolute "$OPT_DIR")"
    DIR="${DIR%/}"
    if [ -n "$remembered" ] && [ -d "$DIR" ] && [ "$(cd "$DIR" && pwd -P)" != "$remembered" ] && [ "$ACTION" = install ]; then
      die "the office server is installed in $remembered already. Run without --dir to update it there, or remove it first (--uninstall)."
    fi
    if [ -n "$remembered" ] && [ ! -d "$DIR" ] && [ "$ACTION" = install ]; then
      die "the office server is installed in $remembered already. Run without --dir to update it there, or remove it first (--uninstall)."
    fi
  elif [ -n "$remembered" ]; then
    DIR="$remembered"
  else
    DIR="$HOME/ai-bridge-office"
  fi
  check_path "The install folder" "$DIR"
}

set_paths() {
  BIN="$DIR/bin/$PROGRAM"
  CTL="$DIR/office-server.sh"
  ENV_FILE="$DIR/office.env"
}

# env_get <file> <key>: the value of the last KEY= line, nothing when there is none.
env_get() {
  [ -f "$1" ] || return 0
  awk -v key="$2" 'index($0, key "=") == 1 { value = substr($0, length(key) + 2) } END { if (value != "") print value }' "$1" | tr -d '\r'
}

# write_file <path> <mode>: standard input into <path>, through a file beside it, so a reader never sees
# half of it.
write_file() {
  local target="$1" mode="$2" tmp
  tmp="$(mktemp "$target.XXXXXX")" || die "cannot write into $(dirname "$target")."
  cat > "$tmp"
  chmod "$mode" "$tmp"
  mv -f "$tmp" "$target"
}

# ─── The program ────────────────────────────────────────────────────────────

fetch() { # fetch <url> <file>
  if command -v curl > /dev/null 2>&1; then
    curl -fsSL --retry 3 --connect-timeout 20 -o "$2" "$1"
  elif command -v wget > /dev/null 2>&1; then
    wget -q -O "$2" "$1"
  else
    die "neither curl nor wget is here to download with. Download $1 on another computer, copy it here and run again with --from <file>."
  fi
}

sha256_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  elif command -v shasum > /dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{ print $1 }'
  else
    die "neither sha256sum nor shasum is here to check the download with."
  fi
}

# check_sum <program> <.sha256 file>: the first word of the .sha256 file is the program's SHA-256.
check_sum() {
  local want have
  want="$(awk 'NR == 1 { print tolower($1) }' "$2" | tr -d '\r')"
  have="$(sha256_of "$1")"
  [ -n "$want" ] && [ "$want" = "$have" ]
}

# program_version <file>: what `<file> --version` says, as x.y.z. A program that cannot run says why.
program_version() {
  local out status=0
  out="$("$1" --version 2>&1)" || status=$?
  if [ "$status" != 0 ]; then
    if [ "$status" = 126 ] || printf '%s' "$out" | grep -qi 'permission denied'; then
      die "this machine does not run programs from $(dirname "$1"): its file system is probably mounted noexec, or SELinux refuses it. Install into a folder on another file system with --dir."
    fi
    die "$1 does not run here ($out)."
  fi
  case "$out" in
    "$PROGRAM "*) printf '%s\n' "${out#"$PROGRAM "}" | head -n 1 | tr -d '\r' ;;
    *) die "$1 is not the office server: --version says '$out'." ;;
  esac
}

VERSION=""
PREVIOUS_VERSION=""

# get_program <file>: the program to install, checked and runnable, in <file>. Sets VERSION.
get_program() {
  local target="$1" base url sums from_version
  rm -f "$target" "$target.sha256"
  if [ -n "$OPT_FROM" ]; then
    OPT_FROM="$(absolute "$OPT_FROM")"
    [ -f "$OPT_FROM" ] || die "--from: $OPT_FROM does not exist."
    cp "$OPT_FROM" "$target"
    if [ -f "$OPT_FROM.sha256" ]; then
      check_sum "$target" "$OPT_FROM.sha256" || { rm -f "$target"; die "$OPT_FROM does not match $OPT_FROM.sha256: the copy is damaged or not that file."; }
      say "Checked $OPT_FROM against its .sha256."
    else
      warn "no $OPT_FROM.sha256 beside it, so the file is not checked; its --version is."
    fi
    chmod 700 "$target"
    from_version="$(program_version "$target")"
    if [ -n "$VERSION" ] && [ "$VERSION" != "$from_version" ]; then
      rm -f "$target"
      die "$OPT_FROM is version $from_version, and --version asks for $VERSION."
    fi
    VERSION="$from_version"
    return 0
  fi
  base="${OPT_BASE_URL:-$DEFAULT_BASE_URL}"
  url="$base/office-server-v$VERSION/$PROGRAM-$VERSION-linux-x64"
  sums="$target.sha256"
  say "Downloading the office server $VERSION from $url"
  if ! fetch "$url" "$target" || ! fetch "$url.sha256" "$sums"; then
    rm -f "$target" "$sums"
    die "could not download $url. If this machine cannot reach that address, download the file and its .sha256 on another computer, copy both here and run again with --from <file>; behind a proxy, set https_proxy."
  fi
  if ! check_sum "$target" "$sums"; then
    rm -f "$target" "$sums"
    die "the download does not match its .sha256; nothing was changed. Run again."
  fi
  rm -f "$sums"
  chmod 700 "$target"
  from_version="$(program_version "$target")"
  if [ "$from_version" != "$VERSION" ]; then
    rm -f "$target"
    die "the downloaded program says it is version $from_version, not $VERSION; nothing was changed."
  fi
}

# ─── The control script ─────────────────────────────────────────────────────

write_control() {
  {
    printf '#!/usr/bin/env bash\n'
    printf "DIR='%s'\n" "$DIR"
    cat <<'CONTROL'
# office-server.sh: start, stop and watch the AI Bridge office server installed in this folder.
# install-office-server.sh wrote it and writes it again at every update, so a change made here is lost.
#
#   office-server.sh start | stop | restart | status | log [lines]
#   office-server.sh watchdog   what the crontab runs every minute: starts the server when it is not
#                               running, and restarts it when it stopped answering
set -u
BIN="$DIR/bin/ai-bridge-office-server"
ENV_FILE="$DIR/office.env"
PASSWORD_FILE="$DIR/admin-password"
PID_FILE="$DIR/office-server.pid"
LOG_FILE="$DIR/office-server.log"
LOCK_DIR="$DIR/office-server.lock"
CRON_MARK="# ai-bridge-office-server"
# The log starts again (the old one kept as .log.1) at a start when it is larger than this.
LOG_KEEP_BYTES=5242880

note() { printf '%s office-server.sh: %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >> "$LOG_FILE"; }

# The KEY=VALUE lines of office.env, exported; comments and anything else are skipped.
load_env() {
  local line key
  [ -f "$ENV_FILE" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    case "$line" in '#'* | '') continue ;; esac
    case "$line" in *=*) ;; *) continue ;; esac
    key="${line%%=*}"
    case "$key" in '' | [0-9]* | *[!A-Za-z0-9_]*) continue ;; esac
    export "$key=${line#*=}"
  done < "$ENV_FILE"
}

# Where to ask: the listen address, with an address that means "every address" asked on this machine.
HEALTH_HOST=""
HEALTH_PORT=""
health_target() {
  local listen="${AI_BRIDGE_OFFICE_LISTEN:-0.0.0.0:7420}"
  HEALTH_PORT="${listen##*:}"
  HEALTH_HOST="${listen%:*}"
  case "$HEALTH_HOST" in
    '' | 0.0.0.0 | '*') HEALTH_HOST=127.0.0.1 ;;
    '[::]') HEALTH_HOST='[::1]' ;;
  esac
}

# The server answers GET /v1/health with "ok": true. Proxies are left out: the question is local.
healthy() {
  local url body
  load_env
  health_target
  url="http://$HEALTH_HOST:$HEALTH_PORT/v1/health"
  if command -v curl > /dev/null 2>&1; then
    body="$(env -u http_proxy -u HTTP_PROXY -u all_proxy -u ALL_PROXY curl -fsS --max-time 5 "$url" 2> /dev/null)" || return 1
  elif command -v wget > /dev/null 2>&1; then
    body="$(env -u http_proxy -u HTTP_PROXY -u all_proxy -u ALL_PROXY wget -q -O - -T 5 "$url" 2> /dev/null)" || return 1
  else
    # Neither is installed: bash's own /dev/tcp, under timeout when there is one.
    if command -v timeout > /dev/null 2>&1; then set -- timeout 5; else set --; fi
    body="$("$@" bash -c 'h="${1#[}"; h="${h%]}"; exec 3<> "/dev/tcp/$h/$2" || exit 1; printf "GET /v1/health HTTP/1.0\r\nHost: %s:%s\r\n\r\n" "$1" "$2" >&3; cat <&3' health "$HEALTH_HOST" "$HEALTH_PORT" 2> /dev/null)" || return 1
  fi
  printf '%s' "$body" | grep -Eq '"ok"[[:space:]]*:[[:space:]]*true'
}

# The process number of this folder's server when it runs: the pid file's, if that process is this
# program (a number the system gave to another process since is not).
running_pid() {
  local pid exe
  [ -f "$PID_FILE" ] || return 1
  pid="$(head -n 1 "$PID_FILE" 2> /dev/null)"
  case "$pid" in '' | *[!0-9]*) return 1 ;; esac
  kill -0 "$pid" 2> /dev/null || return 1
  exe="$(readlink "/proc/$pid/exe" 2> /dev/null)" || return 1
  case "$exe" in
    "$BIN" | "$BIN (deleted)") printf '%s\n' "$pid" ;;
    *) return 1 ;;
  esac
}

# A folder as the lock: an update and the watchdog never stop or start the server at the same time. One
# older than ten minutes was left by a process that died.
take_lock() { # take_lock <seconds to wait>
  local waited=0
  while ! mkdir "$LOCK_DIR" 2> /dev/null; do
    if [ -d "$LOCK_DIR" ] && [ -n "$(find "$LOCK_DIR" -maxdepth 0 -mmin +10 2> /dev/null)" ]; then
      rmdir "$LOCK_DIR" 2> /dev/null
      continue
    fi
    waited=$((waited + 1))
    [ "$waited" -gt "$1" ] && return 1
    sleep 1
  done
  return 0
}
release_lock() { rmdir "$LOCK_DIR" 2> /dev/null || true; }

# locked <command>: run it holding the lock, unless the caller holds it (OFFICE_SERVER_LOCKED=1).
locked() {
  if [ "${OFFICE_SERVER_LOCKED:-0}" = 1 ]; then
    "$@"
    return
  fi
  if ! take_lock 60; then
    echo "An update or the watchdog has held $LOCK_DIR for a minute; try again." >&2
    return 1
  fi
  trap release_lock EXIT
  "$@"
}

rotate_log() {
  local size
  [ -f "$LOG_FILE" ] || return 0
  size="$(wc -c < "$LOG_FILE" 2> /dev/null | tr -d ' ')"
  if [ -n "$size" ] && [ "$size" -gt "$LOG_KEEP_BYTES" ]; then
    mv -f "$LOG_FILE" "$LOG_FILE.1"
  fi
}

start() {
  local pid tries=0
  if pid="$(running_pid)"; then
    echo "The office server is running already (process $pid)."
    return 0
  fi
  if [ ! -x "$BIN" ]; then
    echo "$BIN is missing; run the installer again." >&2
    return 1
  fi
  load_env
  rotate_log
  rm -f "$PID_FILE"
  cd "$DIR" || return 1
  # In a session of its own (setsid), so the end of a login or a Ctrl-C in it never reaches the server.
  # The shell writes its own number and becomes the server, so the pid file names the server itself.
  if command -v setsid > /dev/null 2>&1; then
    setsid sh -c 'echo $$ > "$1"; exec "$2" --admin-password-file "$3"' office-server \
      "$PID_FILE" "$BIN" "$PASSWORD_FILE" >> "$LOG_FILE" 2>&1 < /dev/null &
  else
    nohup sh -c 'echo $$ > "$1"; exec "$2" --admin-password-file "$3"' office-server \
      "$PID_FILE" "$BIN" "$PASSWORD_FILE" >> "$LOG_FILE" 2>&1 < /dev/null &
  fi
  while [ "$tries" -lt 50 ]; do
    if pid="$(running_pid)"; then
      echo "Started the office server (process $pid)."
      return 0
    fi
    tries=$((tries + 1))
    sleep 0.1
  done
  echo "The office server did not start. The end of $LOG_FILE:" >&2
  tail -n 20 "$LOG_FILE" >&2
  return 1
}

# SIGTERM lets the server save the office before it ends; after 30 seconds it is killed, and what it had
# not saved yet (its last few seconds) is lost.
stop() {
  local pid tries=0
  if ! pid="$(running_pid)"; then
    rm -f "$PID_FILE"
    echo "The office server is not running."
    return 0
  fi
  kill -TERM "$pid" 2> /dev/null
  while kill -0 "$pid" 2> /dev/null; do
    tries=$((tries + 1))
    if [ "$tries" -ge 300 ]; then
      echo "The office server did not stop within 30 seconds, so it was killed; its last few seconds are not saved." >&2
      note "killed after 30 seconds without stopping"
      kill -KILL "$pid" 2> /dev/null
      sleep 1
      break
    fi
    sleep 0.1
  done
  rm -f "$PID_FILE"
  echo "Stopped the office server."
}

restart() { stop && start; }

watchdog() {
  take_lock 0 || return 0
  trap release_lock EXIT
  if ! running_pid > /dev/null; then
    note "watchdog: the server was not running; starting it"
    start > /dev/null
    return
  fi
  healthy && return 0
  sleep 10
  healthy && return 0
  if running_pid > /dev/null; then
    note "watchdog: the server did not answer twice in ten seconds; restarting it"
    stop > /dev/null
  fi
  start > /dev/null
}

status() {
  local pid code=0
  load_env
  health_target
  if pid="$(running_pid)"; then
    echo "Running: process $pid, $("$BIN" --version 2> /dev/null)"
  else
    echo "Not running."
    code=1
  fi
  if healthy; then
    echo "Answers: http://$HEALTH_HOST:$HEALTH_PORT/v1/health"
  else
    echo "Does not answer on http://$HEALTH_HOST:$HEALTH_PORT/v1/health"
    code=1
  fi
  echo "Listens on: ${AI_BRIDGE_OFFICE_LISTEN:-0.0.0.0:7420}"
  echo "Data: ${AI_BRIDGE_OFFICE_DATA:-$DIR/office-data}"
  echo "Settings: $ENV_FILE"
  echo "Log: $LOG_FILE"
  if command -v crontab > /dev/null 2>&1 && crontab -l 2> /dev/null | grep -qF "$CRON_MARK"; then
    echo "Kept running by your crontab: started at boot, checked every minute."
  else
    echo "Not in your crontab: after a restart of this machine run $DIR/office-server.sh start"
  fi
  return "$code"
}

case "${1:-}" in
  start) locked start ;;
  stop) locked stop ;;
  restart) locked restart ;;
  status) status ;;
  watchdog) watchdog ;;
  log) tail -n "${2:-50}" "$LOG_FILE" ;;
  is-running) running_pid > /dev/null ;;
  is-healthy) healthy ;;
  lock) take_lock "${2:-60}" ;;
  unlock) release_lock ;;
  *)
    echo "Usage: $DIR/office-server.sh start | stop | restart | status | log [lines]" >&2
    exit 2
    ;;
esac
CONTROL
  } | write_file "$CTL" 700
}

# write_env <listen> <data> <price>: office.env with these settings and every other line it had.
write_env() {
  local listen="$1" data="$2" price="$3" kept=""
  if [ -f "$ENV_FILE" ]; then
    kept="$(awk -v h1="$ENV_HEADER_1" -v h2="$ENV_HEADER_2" '
      $0 == h1 || $0 == h2 { next }
      index($0, "AI_BRIDGE_OFFICE_LISTEN=") == 1 || index($0, "AI_BRIDGE_OFFICE_DATA=") == 1 { next }
      index($0, "AI_BRIDGE_OFFICE_PRICE_PERCENT=") == 1 { next }
      { print }' "$ENV_FILE" | tr -d '\r')"
  fi
  {
    printf '%s\n%s\n' "$ENV_HEADER_1" "$ENV_HEADER_2"
    printf 'AI_BRIDGE_OFFICE_LISTEN=%s\n' "$listen"
    printf 'AI_BRIDGE_OFFICE_DATA=%s\n' "$data"
    if [ -n "$price" ]; then printf 'AI_BRIDGE_OFFICE_PRICE_PERCENT=%s\n' "$price"; fi
    if [ -n "$kept" ]; then printf '%s\n' "$kept"; fi
  } | write_file "$ENV_FILE" 600
}

NEW_PASSWORD=""
OLD_PASSWORD=""

# The server keeps only the password's salted hash in the file: one line that starts like this.
password_is_hashed() {
  local line=""
  if [ -r "$DIR/admin-password" ]; then
    IFS= read -r line < "$DIR/admin-password" || true
  fi
  case "$line" in
    '$pbkdf2-sha256$'*) return 0 ;;
    *) return 1 ;;
  esac
}

ensure_password() {
  local password
  if [ -s "$DIR/admin-password" ]; then
    # A version before the salted hash kept the password itself here. A newer server replaces it with
    # its hash at its first start, so this run is the last that can show it (summary), and the one
    # that has to put it back if the program from before runs again (go_back).
    if ! password_is_hashed; then
      IFS= read -r OLD_PASSWORD < "$DIR/admin-password" || true
    fi
    return 0
  fi
  password="$(od -An -N18 -tx1 /dev/urandom | tr -d ' \n')"
  [ "${#password}" -ge 32 ] || die "could not make a password from /dev/urandom."
  printf '%s\n' "$password" | write_file "$DIR/admin-password" 600
  NEW_PASSWORD="$password"
}

# ─── The crontab ────────────────────────────────────────────────────────────

CRONTAB_STATE=""
CRONTAB_TEXT=""

# read_crontab: the user's crontab into CRONTAB_TEXT. Fails when it cannot be read for another reason
# than that there is none, so a crontab is never written over one that could not be read.
read_crontab() {
  local err
  CRONTAB_TEXT=""
  command -v crontab > /dev/null 2>&1 || return 1
  err="$(mktemp)"
  if CRONTAB_TEXT="$(LC_ALL=C crontab -l 2> "$err")"; then
    rm -f "$err"
    return 0
  fi
  if grep -qi 'no crontab' "$err"; then
    rm -f "$err"
    CRONTAB_TEXT=""
    return 0
  fi
  CRONTAB_STATE="crontab -l failed: $(tr '\n' ' ' < "$err")"
  rm -f "$err"
  return 1
}

# write_crontab <with lines: 1 or 0>: the crontab without this installer's lines, and with them on 1.
write_crontab() {
  local tmp kept status=0
  kept="$(printf '%s\n' "$CRONTAB_TEXT" | awk -v mark="$CRON_MARK" 'index($0, mark) == 0')"
  tmp="$(mktemp)"
  {
    if [ -n "$kept" ]; then printf '%s\n' "$kept"; fi
    if [ "$1" = 1 ]; then
      printf "@reboot '%s' start > /dev/null 2>&1 %s\n" "$CTL" "$CRON_MARK"
      printf "* * * * * '%s' watchdog > /dev/null 2>&1 %s\n" "$CTL" "$CRON_MARK"
    fi
  } > "$tmp"
  if [ "$1" = 0 ] && [ -z "$kept" ] && [ -z "$CRONTAB_TEXT" ]; then
    rm -f "$tmp"
    return 0
  fi
  LC_ALL=C crontab "$tmp" 2> "$tmp.err" || status=$?
  if [ "$status" != 0 ]; then
    CRONTAB_STATE="crontab refused the new lines: $(tr '\n' ' ' < "$tmp.err")"
  fi
  rm -f "$tmp" "$tmp.err"
  return "$status"
}

cron_daemon_runs() {
  if command -v pgrep > /dev/null 2>&1; then
    pgrep -x cron > /dev/null 2>&1 || pgrep -x crond > /dev/null 2>&1 || pgrep -f '[c]ronie' > /dev/null 2>&1
  else
    ps -e -o comm= 2> /dev/null | grep -Eqx 'crond?'
  fi
}

AUTOSTART_TEXT=""
setup_autostart() {
  if ! read_crontab; then
    if [ -z "$CRONTAB_STATE" ]; then CRONTAB_STATE="there is no crontab command on this machine"; fi
    if [ "$AUTOSTART" = cron ]; then
      warn "$CRONTAB_STATE."
      AUTOSTART_TEXT="nothing: $CRONTAB_STATE. After a restart of this machine, run $CTL start (or ask an administrator to let you use crontab)."
    else
      AUTOSTART_TEXT="nothing (--no-autostart): after a restart of this machine, run $CTL start"
    fi
    return 0
  fi
  if [ "$AUTOSTART" = none ]; then
    write_crontab 0 || warn "$CRONTAB_STATE."
    AUTOSTART_TEXT="nothing (--no-autostart): after a restart of this machine, run $CTL start"
    return 0
  fi
  if ! write_crontab 1; then
    warn "$CRONTAB_STATE."
    AUTOSTART_TEXT="nothing: $CRONTAB_STATE. After a restart of this machine, run $CTL start."
    return 0
  fi
  AUTOSTART_TEXT="your crontab: it starts at boot, and a check every minute starts it again if it stops or stops answering."
  if ! cron_daemon_runs; then
    warn "no cron daemon seems to run on this machine, so the crontab lines do nothing until one does; ask an administrator."
  fi
}

# ─── Install and update ─────────────────────────────────────────────────────

ctl() { "$CTL" "$@"; }
unlocked_ctl() { OFFICE_SERVER_LOCKED=1 "$CTL" "$@"; }

# wait_healthy <seconds>: the server answers within that time; it fails at once when the process ends.
wait_healthy() {
  local waited=0
  while [ "$waited" -lt "$1" ]; do
    if ctl is-healthy; then return 0; fi
    if ! ctl is-running; then return 1; fi
    sleep 1
    waited=$((waited + 1))
  done
  ctl is-healthy
}

install_server() {
  local listen data price host port new remembered_data was_running=0 replaced=0 fresh=0

  if [ -z "$OPT_FROM" ]; then
    VERSION="${OPT_VERSION:-$OFFICE_VERSION}"
    if [ -z "$VERSION" ]; then
      die "this copy of the installer names no version: give --version <x.y.z>, or --from <file>. The published one is $INSTALLER_URL"
    fi
    check_version "$VERSION"
  elif [ -n "$OPT_VERSION" ]; then
    check_version "$OPT_VERSION"
    VERSION="$OPT_VERSION"
  fi
  check_platform
  resolve_dir
  mkdir -p "$DIR/bin" || die "cannot make $DIR."
  chmod 700 "$DIR"
  DIR="$(cd "$DIR" && pwd -P)"
  check_path "The install folder" "$DIR"
  set_paths

  # The settings: an option, else what office.env holds, else the default.
  remembered_data="$(env_get "$ENV_FILE" AI_BRIDGE_OFFICE_DATA)"
  listen="$(env_get "$ENV_FILE" AI_BRIDGE_OFFICE_LISTEN)"
  [ -n "$listen" ] || listen="0.0.0.0:$DEFAULT_PORT"
  if [ -n "$OPT_LISTEN" ]; then
    listen="$OPT_LISTEN"
  elif [ -n "$OPT_PORT" ]; then
    check_port "$OPT_PORT"
    listen="${listen%:*}:$OPT_PORT"
  fi
  check_listen "$listen"
  if [ -n "$OPT_DATA" ]; then
    data="$(absolute "$OPT_DATA")"
  elif [ -n "$remembered_data" ]; then
    data="$remembered_data"
  else
    data="$DIR/data"
  fi
  check_path "The data folder" "$data"
  mkdir -p "$data" || die "cannot make the data folder $data."
  data="$(cd "$data" && pwd -P)"
  check_path "The data folder" "$data"
  [ -w "$data" ] || die "the data folder $data is not writable for $(id -un)."
  price="$(env_get "$ENV_FILE" AI_BRIDGE_OFFICE_PRICE_PERCENT)"
  if [ -n "$OPT_PRICE" ]; then price="$OPT_PRICE"; fi
  if [ -n "$price" ]; then check_price "$price"; fi

  # The program, beside the one that runs, checked before anything stops.
  new="$BIN.new"
  get_program "$new"
  if [ -x "$BIN" ]; then
    PREVIOUS_VERSION="$("$BIN" --version 2> /dev/null | sed -n "s/^$PROGRAM //p" | head -n 1)" || PREVIOUS_VERSION=""
  fi

  if [ ! -f "$CTL" ]; then fresh=1; fi
  write_env "$listen" "$data" "$price"
  ensure_password
  write_control

  # Stop, swap and start holding the lock, so the watchdog does not start the old program between.
  ctl lock 60 || die "an update or the watchdog has held $DIR/office-server.lock for a minute; run again."
  trap 'ctl unlock' EXIT
  if ctl is-running; then
    was_running=1
  elif ctl is-healthy; then
    rm -f "$new"
    if [ "$fresh" = 1 ]; then forget_fresh_install "$data"; fi
    die "another office server already answers on ${listen##*:} and this installer did not start it. Stop it first (its data stays where it is), then run again with --data <its data folder> to keep its wallets, desks and looks."
  fi
  if [ "$was_running" = 1 ]; then unlocked_ctl stop > /dev/null; fi
  if [ -f "$BIN" ] && cmp -s "$new" "$BIN"; then
    rm -f "$new"
  else
    if [ -f "$BIN" ]; then
      mv -f "$BIN" "$BIN.previous"
      replaced=1
    fi
    mv -f "$new" "$BIN"
  fi
  if ! unlocked_ctl start > /dev/null 2>&1 || ! wait_healthy 30; then
    go_back "$replaced"
  fi
  ctl unlock
  trap - EXIT

  setup_autostart
  mkdir -p "$(dirname "$LOCATION_FILE")"
  printf '%s\n' "$DIR" | write_file "$LOCATION_FILE" 600

  host="${listen%:*}"
  port="${listen##*:}"
  summary "$host" "$port" "$data" "$was_running"
}

# forget_fresh_install <data folder>: a first install that was refused takes back the files it wrote, so
# it leaves no half install behind.
forget_fresh_install() {
  ctl unlock
  trap - EXIT
  rm -f "$CTL" "$ENV_FILE"
  if [ -n "$NEW_PASSWORD" ]; then rm -f "$DIR/admin-password"; fi
  if [ "$1" = "$DIR/data" ]; then rmdir "$1" 2> /dev/null || true; fi
  rmdir "$DIR/bin" "$DIR" 2> /dev/null || true
}

# go_back <replaced>: the new program did not come up. With the one it replaced, that one runs again.
go_back() {
  local log="$DIR/office-server.log"
  unlocked_ctl stop > /dev/null 2>&1 || true
  if [ "$1" = 1 ] && [ -f "$BIN.previous" ]; then
    mv -f "$BIN" "$BIN.failed"
    mv -f "$BIN.previous" "$BIN"
    # The program that did not come up may have replaced the password with its hash already, and
    # the one from before would take that line for the password itself.
    if [ -n "$OLD_PASSWORD" ] && password_is_hashed; then
      printf '%s\n' "$OLD_PASSWORD" | write_file "$DIR/admin-password" 600
    fi
    if unlocked_ctl start > /dev/null 2>&1 && wait_healthy 30; then
      printf 'install-office-server: version %s did not answer within 30 seconds, so version %s runs again. It is kept as %s.failed. The end of %s:\n' \
        "$VERSION" "${PREVIOUS_VERSION:-before}" "$BIN" "$log" >&2
      tail -n 20 "$log" >&2 2> /dev/null || true
      exit 1
    fi
  fi
  printf 'install-office-server: the office server did not answer within 30 seconds. The end of %s:\n' "$log" >&2
  tail -n 20 "$log" >&2 2> /dev/null || true
  exit 1
}

summary() {
  local host="$1" port="$2" data="$3" updated="$4" name ip address
  name="$(hostname -f 2> /dev/null || hostname 2> /dev/null || echo this-machine)"
  ip="$(hostname -I 2> /dev/null | awk '{ print $1 }')"
  case "$host" in
    0.0.0.0 | '[::]' | '*') address="http://$name:$port" ;;
    127.0.0.1 | localhost | '[::1]') address="" ;;
    *) address="http://$host:$port" ;;
  esac
  say ""
  if [ "$updated" = 1 ] && [ -n "$PREVIOUS_VERSION" ] && [ "$PREVIOUS_VERSION" != "$VERSION" ]; then
    say "The office server is updated from $PREVIOUS_VERSION to $VERSION and running."
  else
    say "The office server $VERSION is running."
  fi
  if [ -n "$address" ]; then
    say "  Address for the app:  $address"
    if [ -n "$ip" ] && [ "$address" = "http://$name:$port" ]; then
      say "                        (or http://$ip:$port)"
    fi
    say "                        Settings > Jira, Bitbucket & Office > Office server, on every computer"
    say "  Admin page:           $address/  (log in with the admin password)"
  else
    say "  It listens on $host:$port only, for a reverse proxy on this machine."
  fi
  if [ -n "$NEW_PASSWORD" ]; then
    if password_is_hashed; then
      say "  Admin password:       $NEW_PASSWORD   (shown this once: the server keeps only its salted hash)"
    else
      say "  Admin password:       $NEW_PASSWORD   (shown this once)"
    fi
  elif [ -n "$OLD_PASSWORD" ] && password_is_hashed; then
    say "  Admin password:       $OLD_PASSWORD   (shown this last time: $DIR/admin-password now keeps only its salted hash)"
  fi
  say "  Forgot the password:  write a new one into $DIR/admin-password, then $CTL restart"
  say "  Data:                 $data"
  say "  Kept running by:      $AUTOSTART_TEXT"
  say "  Control:              $CTL status | stop | start | restart | log"
  say "  Update:               run the install command again"
  say "  Remove:               curl -fsSL $INSTALLER_URL | bash -s -- --uninstall"
  if [ -n "$address" ]; then
    say ""
    say "If other computers cannot reach $address, port $port must be open in this machine's firewall;"
    say "that needs an administrator."
  fi
}

# ─── Uninstall ──────────────────────────────────────────────────────────────

uninstall_server() {
  local data file
  check_platform
  resolve_dir
  if [ -d "$DIR" ]; then DIR="$(cd "$DIR" && pwd -P)"; fi
  set_paths
  [ -f "$CTL" ] || die "no office server is installed in $DIR."
  data="$(env_get "$ENV_FILE" AI_BRIDGE_OFFICE_DATA)"
  ctl lock 60 || die "an update or the watchdog has held $DIR/office-server.lock for a minute; run again."
  trap 'ctl unlock' EXIT
  unlocked_ctl stop
  # The crontab first: a watchdog that ran after the files were gone would only fail, but quietly.
  if read_crontab; then
    write_crontab 0 || warn "$CRONTAB_STATE. Remove the lines that end with '$CRON_MARK' yourself: crontab -e"
  fi
  trap - EXIT
  rm -f "$BIN" "$BIN.previous" "$BIN.failed" "$BIN.new" "$ENV_FILE" "$DIR/office-server.pid" \
    "$DIR/office-server.log" "$DIR/office-server.log.1" "$CTL"
  rmdir "$DIR/bin" "$DIR/office-server.lock" 2> /dev/null || true
  rm -f "$LOCATION_FILE"
  rmdir "$(dirname "$LOCATION_FILE")" 2> /dev/null || true
  if [ "$PURGE" = 1 ]; then
    if [ -n "$data" ] && [ -d "$data" ]; then
      for file in "$data"/office.json "$data"/office.json.*; do
        if [ -f "$file" ]; then rm -f "$file"; fi
      done
      rmdir "$data" 2> /dev/null || true
    fi
    rm -f "$DIR/admin-password"
    rmdir "$DIR" 2> /dev/null || true
    say "Removed the office server, its data and its admin password."
  else
    say "Removed the office server. Kept: the data in ${data:-$DIR/data} and $DIR/admin-password; --uninstall --purge removes them too."
  fi
}

main() {
  parse_args "$@"
  case "$ACTION" in
    help) usage ;;
    install) install_server ;;
    uninstall) uninstall_server ;;
  esac
}

main "$@"
