# cli/ — `ai-bridge` Standalone Launcher

This package is a terminal CLI that runs **the same backend runtime as the JetBrains plugin, in Standalone mode**. Users install it with a single `curl | bash` line and then invoke it with the `ai-bridge` command.

> **What is Standalone mode?** An execution mode in which the Node.js backend is spawned outside the IDE and accessed from a regular browser. It uses the same `backend.mjs` as JetBrains mode, but the client is a browser instead of JCEF. See "Execution Mode Terms" in the root [../CLAUDE.md](../CLAUDE.md).

## Purpose

- Provide the same WebView UX outside JetBrains, in **Standalone mode**
- A separate distribution channel, independent of the plugin — **self-contained using only GitHub Releases**, with no npm dependency
- The plugin and standalone coexist on the same machine without conflict (they share the same port 19846)

## Package Boundary (important)

`cli/` is an **independent package**. It follows these principles:

| Principle | Meaning |
|------|------|
| **One-way dependency** | `cli/` only consumes the build outputs of `backend/` and `webview/` (`backend.mjs`, `webview/dist/`). It does not import their source code. |
| **Runtime independence** | Code inside `cli/` is pure Bash. Node/Python dependencies are forbidden. (The backend it runs naturally needs node.) |
| **Build independence** | cli unit tests must run with `cli/run-tests.sh` alone. They must not require build outputs of other packages. |
| **Version lockstep** | `cli` has no version of its own. Always GitHub Releases tag = plugin = backend = ai-bridge. |

## Architecture

```
User machine
├── ~/.ai-bridge/
│   ├── bin/ai-bridge              ← added to PATH (dispatcher only)
│   ├── commands/            ← subcommand modules (single <name>.sh or <name>/index.sh)
│   ├── lib/                 ← shared domain logic (single <name>.sh or <name>/index.sh)
│   ├── locales/en.sh
│   ├── uninstall.sh
│   ├── .ai-bridge-version         ← installed version stamp
│   └── runtimes/<ver>/      ← runtime cache (backend.mjs + webview/)
│       ├── backend.mjs
│       └── webview/
└── ~/.zshrc (or .bashrc / fish)
    └── # ai-bridge (ai-bridge) ↓  ... ↑  ← idempotent marker
```

Flow when running `ai-bridge run` after installation:

```
ai-bridge run
 │
 ├─[lib/port]    GET http://127.0.0.1:19846/version
 │
 ├─ No response  → [lib/runtime] check cache → download if missing → [lib/spawn] → open browser
 ├─ Our backend  → [lib/version] semver comparison
 │                  ├─ latest  → "already running" + open browser
 │                  └─ outdated → prompt the user → if y, kill → spawn a new one
 └─ Foreign      → error + exit
```

## Separation of File Responsibilities

**Every file is 100 lines or fewer.** When a file exceeds that, turn it into a folder: `<name>/index.sh` (entry point and barrel) + sibling files. `index.sh` defines the main function and `source`s its siblings (in the spirit of React's `index.tsx`/`index.ts`).

### Entry / Installation

| File | Responsibility | External dependencies |
|------|------|----------|
| `bin/ai-bridge` | Path resolution, loading lib·commands in dependency order, locale initialization, `ai_bridge_main` dispatcher | lib/*, commands/* |
| `install.sh` | Pre-checks, asset download, adding to PATH (uses install_util) | curl, tar |
| `uninstall.sh` | Removing only the launcher's own files (`bin/ai-bridge`, `lib/`, `commands/`, `locales/`, `uninstall.sh`, `.ai-bridge-version`, `runtimes/`) and the PATH line (uses install_util, with an inline fallback). The rest of `~/.ai-bridge` is user data shared with the plugin (root CLAUDE.md, "User Data Directory") and stays; `--purge` deletes the whole directory after a y/N question | — |
| `run-tests.sh` | bats entry point (for running cli independently) | bats-core (vendored in `test/bats-core`) |
| `locales/en.sh` | User-facing messages (en = default + fallback; the only shipped locale) | — |

### commands/ — Per-Subcommand Modules

| Module | Responsibility |
|------|------|
| `commands/run/` | `cmd_run` orchestration (`index.sh`) + pure decision `decide_action` (`decide-action.sh`) |
| `commands/list/` | `cmd_list`, argument parsing, help (`index.sh`) + tree rendering (`format.sh`) |
| `commands/stop/` | `cmd_stop` (`index.sh`) + argument parsing (`args.sh`) + termination-mode branching (`modes.sh`) + tree kill (`kill-tree.sh`) + confirmation & single kill (`kill.sh`) |
| `commands/doctor.sh` | `cmd_doctor` environment diagnostics |
| `commands/version.sh` | `cmd_version` + `ai_bridge_self_version` |
| `commands/update.sh` | `cmd_update` forced runtime refresh |
| `commands/self-update.sh` | `cmd_self_update` updates the cli itself |
| `commands/uninstall.sh` | `cmd_uninstall` |
| `commands/help.sh` | `cmd_help` top-level help |

### lib/ — Shared Domain Logic (used by 2 or more commands)

| Module | Responsibility | External dependencies |
|------|------|----------|
| `lib/i18n/` | `t <key> [args...]` translation, locale detection | locales/* |
| `lib/version.sh` | semver comparison, `/version` JSON parsing, GitHub Releases latest lookup | curl |
| `lib/port/` | Occupancy & ours/foreign detection (`status`), listening PID lookup (`discover`), kill seam (`kill`), pid→port via lsof (`lsof`), tree ports & confirmation (`tree`) | curl, lsof/netstat |
| `lib/proc/` | ps snapshot & liveness check (`index`), command/ppid lookup (`accessors`), descendant/child traversal (`descendants`) | ps |
| `lib/backend-detect/` | Command-shape detection (`predicates`), backend root discovery & promotion (`roots`), tree membership (`membership`), prod/dev & origin classification (`classify`) | — |
| `lib/browser.sh` | URL encoding, WebView URL generation, opening the browser | open/xdg-open |
| `lib/spawn/` | Spawn after securing the runtime (`index`), foreground execution & Ctrl+C trap (`foreground`) | node |
| `lib/runtime.sh` | tgz download, cache management, extraction | curl, tar |
| `lib/install_util.sh` | Shell rc detection, adding/removing PATH with idempotent markers | grep, awk |

**Dependency graph**: `bin/ai-bridge` → `commands/*` → `lib/*` → system tools. lib load order: i18n → version → port → proc → backend-detect → browser → runtime → spawn. Cycles are forbidden.

## Command Interface

```
ai-bridge [run]          # default. port check → version comparison → spawn (foreground) → open browser
                   #   variants: -b|--bind <addr> / -p|--port <n>
ai-bridge list           # show the backend + descendant process tree (PID, actual listening port, origin/kind label, /version confirmation)
ai-bridge update         # force-refresh the runtime to latest (if running, graceful kill and then replace)
ai-bridge stop           # terminate the backend tree (including descendants, SIGTERM → 3 seconds → SIGKILL)
                   #   variants: <pid> / --port <p> / --all / --force / --no-tree
ai-bridge version        # show installed ai-bridge / cached runtime / running backend versions
ai-bridge doctor         # environment diagnostics (node path, PATH, cache, port, number of backend processes)
ai-bridge self-update    # update the cli itself (re-runs install.sh)
ai-bridge uninstall      # remove the launcher, keep the user data in ~/.ai-bridge
                   #   variant: --purge (delete the whole ~/.ai-bridge, asks first)
```

The two `run` options are separated into pure parsing (`commands/run/args.sh` — `_parse_run_bind`/`_parse_run_port`), and each parse result flows along a different path.

- **`-b|--bind <addr>`** (default `127.0.0.1`): passes the value to the backend as the `AI_BRIDGE_BIND` environment variable to set the listen host (`spawn/foreground.sh`). A non-loopback address means LAN exposure, so ① a security warning is printed before spawning, and ② only in this case does the backend relax Origin validation to strict same-origin (Origin host == request Host header) (`backend/src/ws/ws-server.ts`). With the default loopback, only the existing allowlist is accepted — DNS-rebinding protection is kept.
- **`-p|--port <n>`** (default `19846`): when given, it overrides the `AI_BRIDGE_PORT` shell variable so that **the whole run** (port_status, `/version` confirmation, graceful kill, browser URL) follows that port, and it is passed to the backend as the `PORT` environment variable at spawn time. When not given, the existing `AI_BRIDGE_PORT` (which may already have been injected via env) is respected.

`list`/`stop` only recognize the independent AI Bridge runtime paths, explicit `AI_BRIDGE_PROJECT_ROOT` entries, or a listening process that returns `appId: com.birkankader.ai-bridge` from `/version`. Shared `backend.mjs`/`server.ts` filenames alone never prove ownership. Foreign listeners/PIDs are refused, including with `--force`. A dev watch backend must be terminated by promoting its `pnpm dev`/`--watch` ancestor to the root; otherwise the watcher brings it back.

**Lifecycle**: every spawn is **foreground**. The user can terminate it with Ctrl+C, and logs flow straight to the terminal. Children are cleaned up with `trap SIGINT SIGTERM`.

## Versioning Model

**ai-bridge = runtime = plugin = GitHub Releases tag** (fully unified).

| Source | Value | Comparison basis |
|------|----|---------| 
| Installed ai-bridge | `~/.ai-bridge/.ai-bridge-version` file | written by install.sh |
| Cached runtime | `runtimes/<ver>/` directory name | — |
| Running backend | `GET /version` JSON response | semver comparison |
| Latest | `gh api /repos/.../releases/latest` → `tag_name` | compared after stripping the `v` prefix |

semver comparison is `lib/version.sh::compare_semver a b` — result: `-1`/`0`/`1`.

## i18n Rules

**Code vs. output distinction**:
- **Code**: variable names, function names, comments, error stacks — English (the project's official common language)
- **User output**: always goes through `t <key> [args...]` — never hardcode raw strings into output functions

```bash
# Wrong
echo "Already running v$ver"

# Right
t running_already "$ver"
```

**Shipped locales**: only `en` (`locales/en.sh`). The Korean, Chinese, and Japanese UI languages have been removed. The lookup mechanism below still supports additional locales as `locales/<lang>.sh`.

**Locale detection order** (`lib/i18n/`::`detect_locale`):
1. `AI_BRIDGE_LANG` env (explicit override)
2. The first 2 letters of the `<lang>_<REGION>.UTF-8` form (e.g. `en_US.UTF-8` → `en`) from `LC_ALL` → `LC_MESSAGES` → `LANG`
3. fallback: `en`

**Key naming**: snake_case, flat. Categories are distinguished by prefix (`err_*`, `update_*`, `doctor_*`, `version_*`, `install_*`).

**Fallback policy**: if a key is missing in a specific locale → look it up in `en` → if it is missing there too, print the `<<key>>` sentinel (to detect missing keys during development).

**Implementation form** (bash 3.2 compatible):
```bash
# locales/en.sh
MSG_en_running_already="Already running v%s on port 19846..."

# locales/<lang>.sh — an additional locale would follow the same pattern
# (hypothetical example; only en.sh ships today)
MSG_tr_running_already="v%s zaten 19846 portunda çalışıyor..."

# lib/i18n/ :: t()
local var="MSG_${AI_BRIDGE_ACTIVE_LOCALE}_${key}"
local template="${!var:-}"  # indirect expansion
printf "$template" "$@"
```

## TDD Rules

In this package, **all of lib/*, commands/*, and bin/ai-bridge are developed with TDD**.

### Cycle

```
1. Write a RED test in test/<module>.bats
2. ./cli/run-tests.sh test/<module>.bats → confirm it fails
3. Minimal implementation of the module (lib/<name> or commands/<name>)
4. Run again → GREEN
5. Refactor → stay GREEN
```

### Test Writing Guide

- For each function, ≥ 1 happy-path test + ≥ 1 edge-case test
- External commands (`curl`, `lsof`, `node`, `tar`) are mocked by **injecting a mock directory at the front of PATH**:
  ```bash
  setup() {
    export MOCK_BIN="$BATS_TEST_TMPDIR/bin"
    mkdir -p "$MOCK_BIN"
    PATH="$MOCK_BIN:$PATH"
  }
  ```
- Common mock helpers live in `cli/test/helpers/` (`mock_curl_response`, `mock_lsof`, etc.)

### Strictly Forbidden

- **Adding lib/* or commands/* functions without tests** — even the orchestration logic in bin/ai-bridge must be broken down into small, testable functions
- **A test going straight to GREEN without passing through RED once** — that means the test verifies nothing

## Build / Distribution

### Assets

Attach the following two to each GitHub Releases tag:

| Asset | Contents | Consumer |
|------|------|--------|
| `ai-bridge-standalone-v<ver>.tgz` | `backend.mjs` + `webview/` (Standalone mode runtime) | downloaded by `ai-bridge` on first run |
| `ai-bridge-cli-v<ver>.tar.gz` | `cli/bin/` + `cli/commands/` + `cli/lib/` + `cli/locales/` + `cli/uninstall.sh` (excluding test, README, CLAUDE.md) | downloaded by `install.sh` at install time |

### Build Commands

```bash
./scripts/build.sh standalone-tgz   # backend + webview → ai-bridge-standalone-v<ver>.tgz
./scripts/build.sh ai-bridge-cli-tgz      # package cli/ → ai-bridge-cli-v<ver>.tar.gz
./scripts/build.sh cli-test         # run bats tests
```

### Release Flow

In the asset-attachment step of its 8 steps, the `/deploy` skill attaches the two tgz files above with `gh release upload`. The existing JetBrains marketplace zip stays as it is.

## Known Constraints

| Constraint | Reason |
|------|------|
| **bash 3.2+ compatibility** | The default bash on macOS is 3.2, so `declare -A` (associative arrays) is not used. i18n is implemented with the variable-prefix pattern (`MSG_<lang>_<key>` + indirect expansion `${!var}`). |
| **node ≥ 18 required** | backend.mjs uses ES2022 + native fetch |
| **Windows not supported (v1)** | Depends on bash. WSL or git-bash is best-effort. A PowerShell port is separate future work. |
| **Depends on POSIX tools** | Assumes `curl`, `tar`, `lsof` (unix)/`netstat` (win-WSL) exist. doctor diagnoses this. |

## Security / Trust Model

- All downloads trust only GitHub Releases over HTTPS. No separate checksum verification (a deliberate decision).
- `install.sh` **modifies the rc file** — handled safely with an idempotent marker (`# ai-bridge (ai-bridge) ↓ ... ↑`). Only lines inside the marker are added/removed.
- Never write to any path other than `~/.ai-bridge/` (exception: the rc file).

## Relationship to the JetBrains Plugin (users must be informed)

What ai-bridge updates is **only the backend runtime used for terminal execution**. The plugin installed in the JetBrains IDE must be updated separately through the marketplace. Show this caution in every update prompt (i18n key: `caution_marketplace`).

Because the plugin and ai-bridge share 19846 on the same machine, **whichever started first, both see the same backend**. If the `/version` response matches, it is reused as-is; if the versions differ, the user is asked whether to replace it.

## Debugging Tips

- **Backend stdout/stderr**: in foreground mode it flows straight to the terminal. There is no separate log file.
- **Missing i18n keys**: the key itself is printed (wrapping it like `>>>> running_already <<<<` makes it more visible — handled in `lib/i18n/`)
- **Debugging mocks**: when running bats tests, use the `--show-output-of-passing-tests` flag to see stdout
- **`ai-bridge doctor`**: the first diagnostic tool. Most environment problems are caught here.

## Unresolved / Out of Scope

- Native Windows support — a PowerShell port is separate work
- Automatic updates (background checks) — respect the user's explicit intent via `ai-bridge update`
- Multiple ports — `ai-bridge run` spawns on the default 19846 but can be overridden with `-p|--port <n>` (the whole run then operates on that port). However, it does not coordinate multiple simultaneous instances. `ai-bridge list`/`stop` also detect and terminate dev and JetBrains trees on arbitrary ports, in addition to prod 19846.
- Log file option — foreground alone is enough. If needed, the user can run `ai-bridge | tee log.txt`.
