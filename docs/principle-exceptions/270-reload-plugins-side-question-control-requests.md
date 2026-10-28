# Run `/reload-plugins` and `/btw` through the undocumented `reload_plugins` and `side_question` control requests

> Last updated: 2026-10-27 16:40 (UTC+3)
> Do not record the revision history by editing this file; check it with `git log -- docs/principle-exceptions/270-reload-plugins-side-question-control-requests.md`.

- Related issue: [#270](https://github.com/Swttch/swttch/issues/270)
- Related PR: [#277](https://github.com/Swttch/swttch/pull/277)

## What we do

We drive the chat CLI with `-p --input-format stream-json`, which the CLI treats as a non-interactive session. In that
mode it leaves `/reload-plugins` and `/btw` out of the `initialize` command list and, if the text is sent anyway,
answers `/<name> isn't available in this environment.` So when the user runs one of them, we write the equivalent
`control_request` to the session's stdin instead:

| Command | Subtype | Arguments |
|---|---|---|
| `/reload-plugins` | `reload_plugins` | none (the answer also carries refreshed `commands` and `agents`) |
| `/btw <question>` | `side_question` | `question` |

The CLI answers with a `control_response`, which reaches the UI as an ordinary CLI event, unedited.

| Where | Code |
|---|---|
| Table (mirrored) | `webview/src/shared/control-request-command.ts`, `backend/src/shared/control-request-command.ts` |
| Node backend | `backend/src/core/handlers/sendControlRequest.ts` (`SEND_CONTROL_REQUEST`) |
| Desktop (Rust) | `desktop/crates/ai-bridge-core/src/handlers/chat.rs` (`SEND_CONTROL_REQUEST`) |
| Webview | `webview/src/contexts/ChatStreamContext.tsx`, `webview/src/hooks/controlRequestResult.ts` |

## Which principle does this violate

**No. 2, "Independence from official support"** — "Do not depend on undocumented internal protocols". Neither
subtype is documented.

No. 4 allows undocumented subtypes as auxiliary optimizations as long as an official command is the first-priority
fallback. Here the official command (sending `/reload-plugins` as text) exists but the CLI refuses it in this mode, so
the fallback cannot do the work; it can only let the CLI say why. That is why this is recorded as an exception rather
than filed under No. 4.

## Under which criterion is this an exception

**Criterion 1 — there is no other alternative.** Both commands work in the terminal, so CLI equivalence says the GUI
must offer them. The CLI only runs them in an interactive terminal session, which a program cannot drive, and
refuses them over stream-json. The control request is the way the CLI's own non-terminal clients run them; there is
no flag or subcommand that does the same.

## What degrades when the subtypes stop working

The fallback stays as it is, and the user is told in both failure cases:

- **The request cannot be delivered** (no writable stdin; the ACK says `sent: false`): the webview sends the command
  as plain text, and the CLI answers with its own message, typically `/<name> isn't available in this environment.`
- **The CLI no longer knows the subtype**: it answers the request with an error `control_response`, which the chat
  shows as an error (`webview/src/hooks/controlRequestResult.ts`).

So:

- **`/reload-plugins` stops working in the GUI.** The user can reload plugins by starting a new chat (a new CLI
  process reads the plugins again) or by running the command in a terminal.
- **`/btw` stops working in the GUI.** The user can ask the question as a normal message.
- **Nothing else changes.** No other command or feature goes through these subtypes. `/context` and `/usage` are
  deliberately not routed here; the CLI lists and runs both for us.

## Conditions under which this exception is no longer justified

- The CLI starts running these commands over stream-json (it lists them in `initialize`, or the text form works).
  Then the entries leave the table and the commands go out as text like every other.
- An official, documented way to run them from a program appears. Then that becomes the first choice.
- The table grows to commands that are not refused as text. Only commands the CLI refuses in this mode **and** that
  have a control-request equivalent belong in it.

## User judgment

On 2026-10-27, while the desktop (Tauri) port was being validated, the project's maintainer was shown that
`SEND_CONTROL_REQUEST` uses these two undocumented subtypes, and decided to record them as an exception with a note on
what degrades when they are missing, keeping the existing text fallback unchanged. The pass-through itself dates from
upstream PR #277 (2026-08-10, closing #270) and had not been recorded until then.
