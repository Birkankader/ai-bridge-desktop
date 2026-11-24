# Git Bash for the agent's commands

On Windows, the built-in agent's commands ran in PowerShell 5.1 or `cmd`. Many models write shell commands the Unix way (`npm ci && npm test`, `grep -rn`, `sed`, `head`), and in PowerShell 5.1 those fail or mean something else.

Where **Git for Windows** is installed, `run_command` and `start_process` now also take `shell: "bash"`, and the agent is told so:

- **Git's own `bash.exe`**, from where its installer put it: `C:\Program Files\Git\bin\bash.exe` (or the 32-bit or per-user install folder). Never a `bash` from PATH, from the project or from WSL.
- **The Unix tools on the PATH.** Git's launcher puts `/usr/bin` and `/mingw64/bin` first, so `cat`, `grep`, `sed`, `tr` and `&&` work as in a Unix shell.
- **Same rules as the other shells.** The command is shown on its approval card and runs in the project folder. A command rule remembers its shell, so a rule made for a PowerShell command does not cover the same words in bash.
- **Only while the command sandbox is off.** Git Bash's runtime cannot start inside the Windows sandbox (the AppContainer): it ends before running anything. So while **Command sandbox** (Settings › Permissions) is on, `shell: "bash"` is refused before any card, with a sentence that tells the agent to use PowerShell or cmd, and the agent is not offered bash at all.
- **Hooks** may name `bash` as their shell too: they run outside the sandbox.

PowerShell stays the default shell, and nothing changes where Git for Windows is not installed: `shell: "bash"` is then refused with a sentence that says so.

## Where this lives

`trusted_shell` and `git_bash` in `desktop/crates/ai-bridge-core/src/native/tools/command.rs`. See [the native runtime notes](../../desktop/NATIVE_RUNTIME.md).
