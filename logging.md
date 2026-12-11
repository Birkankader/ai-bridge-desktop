# Logging System

Records what the Rust side of the app does and all `console.*` output of the WebView to files.

## Structure

| Component | File | Role |
|----------|------|------|
| `logging::init`, `RotatingFile` | `desktop/src-tauri/src/logging.rs` | Opens the two log files, builds the `tracing` subscriber and the level filter, rotates by size (5 MB per file, the last 3 rotations kept), installs the panic hook |
| `LOG_BATCH` handler | `desktop/crates/ai-bridge-core/src/handlers/logging.rs` | Receives the WebView's batches over IPC and writes each entry through `tracing` with the target `webview` (at most 1,000 entries per batch, 32,768 characters per message) |
| `LogForwarder` | `webview/src/api/logging/LogForwarder.ts` | Captures WebView `console.*` → sends batches as `LOG_BATCH` |

The Rust code logs with the `tracing` crate (`tracing::info!` and friends); there is no logging code of its own beyond the file writer.

## Log File Location

```
~/.ai-bridge/logs/
  desktop.log          ← active log of the Rust side
  desktop.log.1        ← rotations: .1 is the newest, .3 the oldest
  desktop.log.2
  desktop.log.3
  webview.log          ← active log of the WebView console
  webview.log.1 … .3
```

Windows: `%USERPROFILE%\.ai-bridge\logs\`. Installations of 0.39 or older logged to `~/.claude-code-for-acme/logs/`; those logs are not carried over. The JetBrains plugin wrote `server.log` and `lifecycle.log` here; the desktop app neither writes nor deletes them.

## Viewing Logs

No terminal or DevTools needed.

| Log | How to open it | Best for |
|-----|----------------|----------|
| UI (front-end) log | In the chat input type `/` (or press **Commands**), search **Copy UI log** and press Enter. The window's console log since start-up is copied to the clipboard. | UI problems in one window |
| App log | Open `~/.ai-bridge/logs/desktop.log` (Windows `%USERPROFILE%\.ai-bridge\logs\desktop.log`) from your file manager or an editor. | The CLI, sessions, updates, an unresponsive window |
| WebView log | `~/.ai-bridge/logs/webview.log` holds the same console output as **Copy UI log**, from every window, with the session id of each line. | Problems that need the console history of a window that is already closed |
| Live console | **Settings → Advanced → Developer tools** opens the DevTools of the web view. A debug build, and `bash ./scripts/build.sh desktop-dev`, also print the Rust lines to the terminal that started them. | Watching while reproducing |

The bug report template (`.github/ISSUE_TEMPLATE/bug-report.yml`) asks for the app version, your OS, `claude --version` and an excerpt of `desktop.log`.

### When the app froze

`desktop.log` tells the kinds of freeze apart (`desktop/src-tauri/src/hang_watch.rs`):

| Line | Meaning |
|------|---------|
| `the system is going to sleep`, `the system woke up` | When the machine slept and woke (Windows) |
| `the window thread has not answered: every window is frozen until it does` | The thread that draws every window and carries every message is stuck; written once after 10 seconds of awake time, then `the window thread answers again` with how long it took |
| `page process exited: the page is loaded again` | A window's page process ended (with `reason` and `exit_code`); the app loads the page again |
| `page process unresponsive` | WebView2 says the page stopped answering the user; only logged, the page may finish what it is doing |
| `browser process exited`, `GPU process exited`, ... | Another WebView2 process ended; only logged |
| `messages that arrived while a key was being handled were handled after it` | A focus, key or mouse message reached a window while tao was handling a key, with its keyboard lock held; it was handed over after the key (`handed`) or dropped because it no longer held (`dropped`, a focus the window no longer had). Before this guard (`desktop/src-tauri/src/key_reentry.rs`) such a message stopped the window thread for good: tao asked for the lock it already held |

For a report, send `desktop.log` and `webview.log` (not only the rotations `.1` to `.3`): they hold the minutes around the freeze.

A window thread that never answers again, with the process using no CPU, is waiting for something that will not come. While it is still frozen, a dump shows what: Task Manager → Details → `ai-bridge-desktop.exe` → right click → Create dump file (it is written to `%TEMP%`; it holds the process's memory, chats included). The main thread's stack, read against the `ai_bridge_desktop.pdb` of the same build (`desktop/target/release/` on the machine that built the release, until it is rebuilt), names the lock or call it waits in.

## Click-to-log a chat message

Clicking a message in the chat is the production way to capture the exact entry a
problem is in — no DevTools needed.

- The row's click handler prints the original JSONL entry, its index in the loaded
  list, and the whole loaded transcript to the WebView console
  (`ChatMessageArea.tsx`, `onDebugMessage`). The full list is included on purpose:
  it shows where the clicked entry sits and how tool results were merged into it.
- `LogForwarder` intercepts that `console.log`, so the same text reaches
  `~/.ai-bridge/logs/webview.log` with source `[webview]` and the session id — the
  click output is in the log file even when the console is never opened.
- The jump-to-message button on a pinned bubble stops the click, so scrolling back
  to a message does not add a log line of its own.
- Each non-string argument is serialized up to 256 KB and cut with a
  `…[truncated: over 262144 characters]` marker, so clicking in a long session
  cannot freeze the page. The newest entries also stay readable in the web view's
  console through `window.ccgLogs.text()` / `.copy()` (32 MB cap).

## Log Format

`webview.log` keeps one line per console entry:

```
{ISO timestamp} {LEVEL} [{source}][{sessionId?}] {message}
```

Example:
```
2026-03-13T14:31:00.345Z LOG [webview][abc123] SessionDropdown rendered
```

The timestamp is the page's own, the level is the console's (`LOG`, `INFO`, `WARN`, `ERROR`, `DEBUG`), and the session id is left out when the page had none.

`desktop.log` is written as `tracing` prints it: a timestamp, the level, the Rust module that logged, the message and any `name=value` fields. The first line of a run names the version and the folder:

```
{ISO timestamp}  INFO {module path}: AI Bridge Desktop starting version=… dir=…
```

A page message is redacted before it is written: a PEM private key block, `Bearer`/`Basic` credentials, the value of a key such as `apiKey`, `password`, `token` or `authorization`, and well-known token shapes (`sk-…`, `ghp_…`, `github_pat_…`, `xoxb-…`, `AKIA…`, `AIza…`, a JWT) become `[redacted]`. Redaction runs before the 32,768-character cut, so a token cannot survive as a fragment at the boundary. Ordinary text, paths and numbers are written as they came.

## Levels

- **The Rust side** logs at `info` by default. Set the environment variable `AI_BRIDGE_LOG` before the app starts to change it: `AI_BRIDGE_LOG=debug`, or per module `AI_BRIDGE_LOG=ai_bridge_core=trace,info` (the syntax of `tracing`'s `EnvFilter`). A value that cannot be read falls back to `info`.
- **The WebView's lines** are never filtered by that level. The page chooses what it logs, and a debug line dropped here could not be recovered when a bug report needs it. `webview.log` takes every level the page sent.

## IPC

The WebView does not write the files itself. `LogForwarder` batches the console output and sends it as `LOG_BATCH`, a fire-and-forget message (no reply) from the WebView to the core. A batch is bounded (1,000 entries, 32,768 characters per message, longer text is cut with a `[truncated: …]` marker and extra entries are dropped with one warning), so a runaway page cannot fill the disk through one message.

## Rules

- **One subscriber, installed once** at start-up, after the import of the previous installation's data (nothing may write into `~/.ai-bridge` before that import) and only in the primary instance: a second launch must leave no trace.
- **Logging never fails the app**: without a writable log folder the app runs with stderr logging only (a `desktop.log` that cannot be opened is reported on stderr).
- **Rotation never loses a line**: every line goes through the file's lock, which rotates before the line that would overflow it. A rename that fails (another program has the file open) leaves the current file in place: a large log is better than a lost line.
- **Bounded folder**: two files, each at most 5 MB plus three rotations of 5 MB, so at most about 40 MB, without a cleanup job.
- **Panics are logged** with their location before the default hook prints them.

## Initialization Flow

### Rust (`desktop/src-tauri/src/lib.rs`)

```
setup() {
  // the single-instance plugin has already let this instance through
  import_legacy_data_dir(home)   // 1. before anything writes ~/.ai-bridge (the logger creates it)
  logging::init(logs_dir)        // 2. open desktop.log and webview.log, install the subscriber
  logging::install_panic_hook()  // 3. log panics with their location
  // ... build the host and the services, open the first window
}
```

### WebView (`main.tsx`)

```
initLogForwarder()       // Initialize before the app renders
// ... React rendering ...
// In SessionContext, call getLogForwarder().setSessionId() when currentSessionId changes
```
