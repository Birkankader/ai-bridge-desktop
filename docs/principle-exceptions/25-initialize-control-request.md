# Read the model and command lists from the undocumented `control_request{subtype:"initialize"}`

> Last updated: 2026-10-27 16:40 (UTC+3)
> Do not record the revision history by editing this file; check it with `git log -- docs/principle-exceptions/25-initialize-control-request.md`.

- Related PR: [#25](https://github.com/Swttch/swttch/pull/25) (upstream, where the probe replaced the hardcoded model table)

## What we do

To fill the model picker, the effort levels and the slash-command palette, we start a short-lived CLI for the project
(`-p --input-format stream-json --output-format stream-json`), write
`{"type":"control_request","request_id":"config_init","request":{"subtype":"initialize"}}` to its stdin, and forward
the `control_response` to the UI unedited (`GET_CLI_CONFIG`). The answer carries `models` (value, display name,
effort support), `commands` (built-in commands, skills and plugin commands the CLI accepts in this mode), `agents`,
the output styles and the signed-in account.

| Where | Code |
|---|---|
| Node backend | `backend/src/core/features/loadCliConfig.ts` |
| Desktop (Rust) | `desktop/crates/ai-bridge-core/src/cli/load_cli_config.rs`, `handlers/cli_config.rs` |
| Webview | `webview/src/contexts/CliConfigContext.tsx` and the pickers that read `controlResponse.response.response` |

## Which principle does this violate

**No. 2, "Independence from official support"** — "Do not depend on undocumented internal protocols". `initialize`
is a subtype of the stdin protocol that `claude --help` does not document.

It is not covered by No. 4 ("communication we control directly is our own asset"): No. 4 allows undocumented
subtypes only as auxiliary optimizations with an official command as the first-priority fallback, and this one has no
official command behind it.

## Under which criterion is this an exception

**Criterion 1 — there is no other alternative.**

The CLI has no command that prints its model list or its command list. A CLI user learns them inside the interactive
session (`/model`, the `/` menu); neither is reachable from a program. The only other way to fill the pickers is the
one PR #25 removed: a model table and a command list written into our code. That copy goes stale with every CLI
release, cannot know the account's catalogue (a model the account has or lacks), and cannot see the user's own
skills, plugin commands and agents. It would put CLI equivalence further away, not closer.

**Criterion 3 — it is the most fundamentally correct way.** The lists come from the same CLI, the same version, the
same config directory and the same project that the chat will run in, so the UI offers exactly what the CLI will
accept.

## What degrades when `initialize` stops working

If the subtype disappears, changes shape, or the probe times out (15 s), `GET_CLI_CONFIG` answers `null`. That is the
fallback, and it stays as it is:

- **Chat keeps working.** Messages, permissions, tool use, sessions and history do not use this answer. The CLI
  runs with the model from the user's settings, and slash commands typed in full are sent as text and run by the CLI
  as before.
- **The model picker is empty** (it shows the current model's raw name instead of a list), effort levels are not
  offered, and `/model <name>` cannot be matched against a list.
- **The slash-command palette lists no CLI commands, skills or agents.** Only our own items remain (for example the
  commands of [#270](./270-reload-plugins-side-question-control-requests.md)).
- The output-style choices and the account details that come with the answer are missing from the places that
  show them.

Nothing pretends: the UI shows empty lists, never a made-up catalogue. Opening the command palette asks again.

## Conditions under which this exception is no longer justified

- The CLI gains an official, machine-readable way to list models and commands (for example `claude models --json`
  or a documented field in `system/init` covering everything `initialize` returns). Then that path becomes the
  first choice and `initialize` at most an optimization behind it.
- Losing `initialize` starts to break chat itself rather than emptying the pickers. The probe must stay a separate
  process whose failure only empties lists.

## User judgment

On 2026-10-27, while the desktop (Tauri) port was being validated, the project's maintainer was shown that
`GET_CLI_CONFIG` depends on `initialize` with no official command behind it, and decided to record it as an exception
with a note on what degrades when it is missing, keeping the existing fallback unchanged. The probe itself dates from
upstream PR #25 (2026-05-19) and had not been recorded until then.
