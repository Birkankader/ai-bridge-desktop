# A simulated provider

For running a long chat through many faults without a gateway, a key or days of waiting:

```
ai-bridge-agent-tools run --cwd <dir> --simulate <script.json> [--turns <n>] [--simulate-home <dir>] "prompt"
```

A script answers each model request. Everything above the socket runs for real: the stream parser, retries, recovery, compaction and the journal. Waits only move a counter, so a day-long outage takes no time, unless the script sets `realTime`.

```json
{"repeat": true, "steps": [
  {"reply": "A clean answer", "times": 3},
  {"status": 429, "retryAfter": 30, "times": 2},
  {"cut": "half an answer"},
  {"overflow": true},
  {"slow": ["slowly, ", "a chunk at a time"], "delayMs": 200},
  {"sensitive": "stopped by the filter"}
]}
```

| Step | What the provider does |
|------|------|
| `reply`, `toolCall` | Answers, or calls a tool |
| `status` (`retryAfter`, `body`) | Answers with this HTTP status |
| `connectionFailure` | Cannot be reached |
| `cut`, `ended` | The stream breaks off, or ends with no finish reason |
| `overflow`, `overflowStop` | The context does not fit, as an error or as a stop reason |
| `slow` (`delayMs`) | Sends its chunks with a delay |
| `sensitive`, `length` | Stops on the content filter or the output limit |
| `malformed`, `frames` (`done`) | Sends an unreadable frame, or these exact frames |

`times` repeats a step, `purpose` keeps it for one kind of request (`chat`, `compaction`, and so on) and `usage` sets the reported tokens. Top-level `contextWindow` sets the window and `repeat` starts again at the end. A request with no step left gets an HTTP 400 that says so.

The run ends with a line of JSON: whether the journal is valid, how many turns completed, the faults that were played and the time that was waited out. The exit code is 0 only when the journal is valid and the last turn completed. When the last turn did not end well, its reason goes to stderr beside the report; `--session` with a chat that is not there is refused with exit code 2, as without `--simulate`. Leave `--session` out to start a new chat.

## It cannot reach anything real

Nothing in the app can turn a simulation on: no setting or message names it, and a profile cannot hold its endpoint. A console run uses a new folder under the temporary folder, kept so its journal can be looked at, or the one `--simulate-home` names, which is refused if it holds provider settings. It does not read your profiles or your credential store.

The script replaces the model, not the tools. A tool call in a script really runs in `--cwd`, under the usual sandbox and approvals. A simulated run takes no workspace snapshots and does not flush the journal to disk for each record.
