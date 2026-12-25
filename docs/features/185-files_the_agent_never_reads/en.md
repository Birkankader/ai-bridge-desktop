# Files closed to the file tools, and the network in Bypass permissions

Two settings in **Settings › Permissions** narrow what the built-in agent can reach.

## Files closed to the file tools

Some files should never reach a model, whatever the chat asks: a `.env` with real keys, a folder of certificates, the notes of a customer. **Files closed to the file tools** takes a list of patterns, separated by commas, in the shape of `.gitignore` lines:

| Pattern | What it keeps from the agent |
|------|------|
| `.env`, `*.pem`, `secrets` | A file or folder of that name anywhere in the project |
| `config/prod/*.json`, `/private` | A path from the top of the project folder |
| `~/.ssh` | A path under your home folder |
| `//etc/ssl`, `C:/keys` | An absolute path |

A folder that matches takes everything under it. Case does not count on Windows. The list is empty until you fill it, and it lives only in your own settings file: a project cannot add to it or take from it.

What the agent's file tools do with a file on the list:

- **Reading it by name is refused**, with a sentence that names this setting: `read_file`, listing it, searching it, its outline. A file whose name marks it as secret (`.env.production`, `.npmrc`) would normally ask you first; on the list, it is refused without asking.
- **Every walk leaves it out**, with everything under it: a folder listing, a text search over the project, the symbol tools (`find_definitions`, `find_references`, `map_project`) and the code index of `search_code`, which never cuts or embeds it and drops it at its next pass if it was there before.
- **Changing it is refused** too: `edit_file`, `write_file` and an edit of `apply_patch`.
- **`git_diff` shows it by name only**, without its changes, as it already did for a secret file.

A command is not covered, and the row says so. What `cat .env` reads is the command's: its approval card shows the command before it runs, and in Bypass permissions there is no card. The list is meant to keep the agent's own tools away from files, not to sandbox the shell.

## Network in Bypass permissions (Windows)

With the command sandbox on, a command runs in a Windows AppContainer with no network, and its approval card has a box to allow the network for that one run. In Bypass permissions there is no card, so the app gives every command the network rather than let a build that needs it fail.

**Network in Bypass permissions (Windows)** lets you turn that off. Off, the commands that mode runs without asking stay in the sandbox without the network, and the agent is told so: a command that needs the network fails, and the agent says why. It matters only while the command sandbox is on, and only on Windows, where the sandbox exists. It is on by default, as before.

## Saving both rows works (fixed on 2026-11-25)

In 0.50.0 and 0.50.1 neither row could be saved: the app did not list `nativeReadDeny` and `fullAccessNetwork` among its known settings, so a change in Settings was refused as an unknown key and never reached the file. A value written into `~/.ai-bridge/settings.js` by hand was read all along. Both are known settings now, written into the file with a comment like the others.

## Where this lives

`desktop/crates/ai-bridge-core/src/native/read_deny.rs` and `sandbox::full_access_network`; the rows are `webview/src/pages/SettingsPage/Permissions/`. See [the native runtime notes](../../desktop/NATIVE_RUNTIME.md).
