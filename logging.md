# Logging System

Records all `console.*` output from the backend and the WebView to a file.

## Structure

| Component | File | Role |
|----------|------|------|
| `FileLogger` | `backend/src/logging/file-logger.ts` | File writing, rotation (50 MB per file), size cap (256 MB in total) |
| `LogWebSocketServer` | `backend/src/logging/log-ws.ts` | Dedicated `/logs` WebSocket, receives WebView logs |
| `Logger` | `backend/src/logging/logger.ts` | Facade. Integrates console interception + FileLogger + LogWS |
| `LogForwarder` | `webview/src/api/logging/LogForwarder.ts` | Captures WebView console.* → sends batches to the backend |
| `LifecycleJournal` | `backend/src/logging/lifecycle-journal.ts` | One short line per backend lifecycle event in `lifecycle.log` |

## Log File Location

```
~/.ai-bridge/logs/
  server.log                                  ← active log
  server-20260313T153000123Z-4242-0.log       ← archive (timestamp, pid, sequence)
  lifecycle.log                               ← backend starts, exits and restarts
```

Windows: `%USERPROFILE%\.ai-bridge\logs\`. Installations of 0.39 or older logged to `~/.claude-code-for-acme/logs/`; those logs are not carried over.

## Viewing Logs

No terminal or DevTools needed.

| Log | How to open it | Best for |
|-----|----------------|----------|
| WebView (front-end) log | In the chat input type `/`, search **Copy plugin front log** and press Enter. The tab's console log since start-up is copied to the clipboard. | UI problems in one chat tab |
| Backend log | Open `~/.ai-bridge/logs/server.log` (Windows `%USERPROFILE%\.ai-bridge\logs\server.log`) with **File → Open…** in the IDE or from your file manager; `lifecycle.log` next to it lists backend starts, exits and restarts. | The CLI, sessions, an unresponsive panel |
| IDE log | **Help → Show Log in Explorer / Finder / Files** opens the folder with `idea.log`; in JetBrains mode every backend stderr line is logged there too, prefixed `[Node.js]`. | Crashes, freezes, Java stack traces |
| Live console | JetBrains: **Settings → IDE integration → Developer tools → Open**. Browser (standalone): the browser's own developer tools. | Watching while reproducing |

The bug report template (`.github/ISSUE_TEMPLATE/bug-report.yml`) asks for the same three logs.

## Click-to-log a chat message

Clicking a message in the chat is the production way to capture the exact entry a
problem is in — no DevTools needed.

- The row's click handler prints the original JSONL entry, its index in the loaded
  list, and the whole loaded transcript to the WebView console
  (`ChatMessageArea.tsx`, `onDebugMessage`). The full list is included on purpose:
  it shows where the clicked entry sits and how tool results were merged into it.
- `LogForwarder` intercepts that `console.log`, so the same text reaches
  `~/.ai-bridge/logs/server.log` with source `[webview]` and the session id — the
  click output is in the log file even when the console is never opened.
- The jump-to-message button on a pinned bubble stops the click, so scrolling back
  to a message does not add a log line of its own.
- Each non-string argument is serialized up to 256 KB and cut with a
  `…[truncated: over 262144 characters]` marker, so clicking in a long session
  cannot freeze the page. The newest entries also stay readable in the browser
  console through `window.ccgLogs.text()` / `.copy()` (32 MB cap).

## Log Format

```
{ISO timestamp} {LEVEL} [{source}][{sessionId?}] {message}
```

Example:
```
2026-03-13T14:30:22.123Z ERROR [node-backend] WebSocket server listening on port 3456
2026-03-13T14:31:00.345Z LOG [webview][abc123] SessionDropdown rendered
```

## WebSocket Channels

| Path | Purpose |
|------|------|
| `/ws` | Chat/streaming (existing) |
| `/logs` | Logs only (WebView → backend log transmission + real-time log broadcast) |

## Rules

- **No external logging libraries**: implemented directly on `fs/promises` file handles
- **Console interception must keep the original functions**: in JetBrains mode, Kotlin reads stderr, so the original `console.error` etc. must still write to stderr
- **Re-entrancy prevention**: calling console from inside the Logger causes infinite recursion, so it is blocked with the `isIntercepting` flag
- **No log loss during rotation**: every line goes through one write queue, which rotates before the line that would overflow the file. The queue is capped at 2 MB; if it overflows, file logging stops with one error on stderr while console output continues.
- **Graceful shutdown**: `close()` waits for the queue to drain, then closes the file
- **Initialization order**: `initLogger()` → `interceptConsole()` → start the server → `setLogWs()` (while LogWS is not yet set, logs are only written to the file)

## Rotation

- **Trigger**: before a line would push `server.log` past 50 MB (and at start-up when it already is)
- **Archive filename**: `server-{timestamp}-{pid}-{sequence}.log` (timestamp: ISO 8601 with `:` and `.` removed)
- **Retention limit**: the oldest archives are deleted until the archives plus a full 50 MB for the live file fit in 256 MB
- **Buffering during rotation**: the write queue above — there is no separate rotation buffer

## Initialization Flow

### Backend (`server.ts`)

```
main() {
  initLogger()           // 1. Initialize FileLogger immediately
  logger.init()          // 2. Create the log directory + open the WriteStream
  logger.interceptConsole()  // 3. From here on, capture all console.*
  // ... start the server ...
  logger.setLogWs(logWs)    // 4. Set the LogWS reference (WS broadcasting starts after this)
}
```

### WebView (`main.tsx`)

```
initLogForwarder()       // Initialize before the app renders
// ... React rendering ...
// In SessionContext, call getLogForwarder().setSessionId() when currentSessionId changes
```
