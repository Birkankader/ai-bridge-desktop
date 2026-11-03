# Commands without the Windows sandbox

On Windows the built-in agent runs every command in an AppContainer: no network, read and
write only inside the project, and nothing else of yours. That keeps a command from reaching
what it was not given, but on some machines, often a managed office PC, it blocks ordinary
work as well. Git can stop with `fatal: Unable to read current working directory: Permission
denied` before it does anything, a build cannot read its configuration outside the project,
and a package manager cannot download anything.

Settings › Behaviour & permissions now has **Command sandbox (Windows)**. It is on by default.
Turn it off and the built-in agent's commands run the way they always have on Linux and macOS:
with your own file and network access.

## What stays the same

- **Every command still asks.** The approval card, **Allow this exact command for this chat**,
  your command rules, your denied commands and the bypass mode all work as before.
- The command still runs under a job that ends it, and everything it started, when it finishes,
  times out or is stopped.
- Restore still undoes what a command changed inside a Git work tree, and only there.

## What changes when it is off

- The card says **The command sandbox is off in Settings: this command runs with your own file
  and network access** instead of the sandbox's folders, and there is no **Allow network for
  this command** checkbox, because the command already has the network.
- The agent is told too: the `run_command` and `start_process` descriptions and the system
  prompt say the commands are not sandboxed, so it stops steering around the container.
- A background process from `start_process` can now be reached from your browser over
  `localhost`, which an AppContainer process could not.
- Delegated tasks follow the same switch.

The setting is read again for each command, so a command runs the way its card said. An exact
grant you gave a command while the sandbox was on does not cover the same command after you
turn it off; the card asks once more. A command rule and the bypass mode do cover it, because
you chose those yourself.

## Where it is read

Only from your global settings file, `~/.ai-bridge/settings.js` (`commandSandbox: false`). A
project's settings never turn it off, so a repository cannot widen what its own commands can
reach. On the **This project** tab the switch is disabled and says so. Only an explicit `false`
turns the sandbox off: a missing value, or a settings file the app cannot read, keeps it on.

## Honestly

Off, a command can read, change and delete anything your Windows account can, and reach any
network your computer can. The approval card is the only check left, so read it before you
allow a command. Together with the bypass mode nothing stands between the model and your
account.

## What is not here

- No switch per project or per chat, and no automatic fallback: a command whose sandbox fails
  to start still does not run while the sandbox is on.
- No change on Linux and macOS, which have no command sandbox, nor to the terminal panel, which
  was never sandboxed.
- No change to Claude Code, OpenCode or other external agents, which run their commands their
  own way.
