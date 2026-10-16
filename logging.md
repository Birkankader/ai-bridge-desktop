# Logging System

Records all `console.*` output from the backend and the WebView to a file.

## Structure

| Component | File | Role |
|----------|------|------|
| `FileLogger` | `backend/src/logging/file-logger.ts` | File writing, rotation (5MB), capacity management (2GB) |
| `LogWebSocketServer` | `backend/src/logging/log-ws.ts` | Dedicated `/logs` WebSocket, receives WebView logs |
| `Logger` | `backend/src/logging/logger.ts` | Facade. Integrates console interception + FileLogger + LogWS |
| `LogForwarder` | `webview/src/api/logging/LogForwarder.ts` | Captures WebView console.* → sends batches to the backend |

## Log File Location

```
~/.claude-code-gui/logs/
  server.log                          ← active log
  server-20260313T153000123Z.log      ← archive
```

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

- **No external logging libraries**: implemented directly on top of `createWriteStream`
- **Console interception must keep the original functions**: in JetBrains mode, Kotlin reads stderr, so the original `console.error` etc. must still write to stderr
- **Re-entrancy prevention**: calling console from inside the Logger causes infinite recursion, so it is blocked with the `isIntercepting` flag
- **No log loss during rotation**: use the `isRotating` + `rotationBuffer` mechanism
- **Graceful shutdown**: `stream.end()` + wait for the `finish` event (5-second timeout)
- **Initialization order**: `initLogger()` → `interceptConsole()` → start the server → `setLogWs()` (while LogWS is not yet set, logs are only written to the file)

## Rotation

- **Trigger**: when the active log (`server.log`) exceeds 50MB
- **Archive filename**: `server-{timestamp}.log` (timestamp: ISO 8601 with `:` and `.` removed)
- **Retention limit**: 2GB total for the `logs/` folder; when exceeded, the oldest archives are deleted first
- **Buffering during rotation**: `isRotating` flag + entries queued in `rotationBuffer[]` → flushed after the new stream is opened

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
