# Permission rules: stop approving the same command forty times

A solo user typing `cargo test` all day approved the same command card forty
times. A chat now remembers a command **prefix** the user chose, so a covered
command runs without a card, and a single command can be given network reach for
one run on Windows. Nothing else widened: every rule is created by the user, on
the card of the exact command it covers, and anything that could chain or
substitute, or redirect anywhere but the null device, still asks. Later releases
added commands the agent may never run, and a way to give it a secret without
pasting it into the chat.

## What a command card offers

For the built-in agent, a command's approval card gains one answer beside
**Allow once**, **Allow this exact command for this chat** and **Deny**:

- **Always allow commands starting with `cargo test`** — the app proposes the
  program plus its first argument, or for a well-known tool with subcommands
  (`gh`, `git`, `npm`, `pnpm`, `yarn`, `cargo`, `docker`, `kubectl`, `go`,
  `dotnet`, `pip`, `uv`, `bun` and a few more) the whole operation: `gh pr view 1`
  proposes `gh pr view`, not `gh pr`. The prefix is editable before anything is
  remembered, and the scope is either **This chat only** or **All chats**. The
  answer is stored only when the user confirms it.

The exact-command answer is unchanged, and the card still names the exact shell,
working directory, timeout and environment digest it will run with.

On Windows only, the card also has a **Allow network for this command**
checkbox, off by default. It is one command's reach, not a setting.

> **Fixed (2026-11-03):** up to 0.20.0 the checkbox never reached the command.
> Windows gives a sandboxed process only the capabilities named when it starts,
> and the sandbox named none, so a command allowed the network was still denied
> it. That one command now holds `internetClient`; a command without the
> checkbox still has no network.

## What a rule covers

A rule matches only when the whole command is **one simple command** that the
shell can resolve without chaining, redirecting or substituting. When the command
contains any of `; & | > <` backtick, a newline, `%`, `^`, `$(`, `@(`, `{`, `}`
or `(`, `)`, or a quote the parser cannot fully resolve, the rule does not match
and the ordinary card is shown. `cargo test; rm -rf /`, `cargo test && curl x`,
`cargo test$(x)`, a newline followed by `rm`, `CARGO_TEST=1 cargo test`,
`cargo.exe test`, `./cargo test` and PowerShell's `cargo test | iex` all ask
again. When unsure, it asks.

Two endings are looked through, because long unattended runs are full of them:

- **Harmless redirection:** `2>&1`, and output sent to that shell's own null
  device: `> /dev/null` and `2>/dev/null` in a POSIX shell, `$null` in PowerShell,
  `NUL` in cmd. In PowerShell `> /dev/null` writes a file, so it asks there, and
  `cargo test > out.txt` always asks.
- **One last pipe to a read-only filter:** `head`, `tail`, `grep`, `rg`, `wc`,
  `sort`, `uniq` and `cut`, or PowerShell's `Select-Object -First 5` (`-Last`,
  `select`) and `Select-String pattern` (`sls`). Each filter's arguments are
  checked as well, since `sort -o`, `uniq a b` and `rg --pre` write or run things.

So a `cargo test` rule covers `cargo test 2>&1 | tail -20`, while
`cargo test 2>&1 | tail -5; rm -rf x`, `git log | sh` and `tail $(x)` ask. A quoted
metacharacter also asks; this is a narrow list and not a shell parser.

The comparison is on whole words and case-sensitive, so `cargo testx` does not
match `cargo test`, and a program given with a path matches only a rule with that
same path. A rule also binds:

- the **shell** it was created in;
- the **working directory root** (the project) it was created in, with the
  command's `cwd` inside it;
- the **command environment digest** captured at creation, so a changed
  `commandEnv` asks again.

A rule never carries network: a rule cannot grant network, and the rule answer
disappears while the network checkbox is on. Rules run in the same sandbox as any
other command. `.git` writes and hardlinked files keep asking, as before.

A rule whose first word is a shell, interpreter or launcher (`bash`, `sh`, `cmd`,
`powershell`, `wsl`, `env`, `sudo`, `python`, `node`, `npx`, `iex`,
`Invoke-Expression`, and the rest of the list in the policy) needs at least two
words and a second word that is not a flag. A one-word rule for `python`, or
`python -c`, would let anything after it run, so the core refuses to store it.
A rule already in the file that breaks this stays in the file, is listed as
**inactive** with the core's reason in Settings, and matches nothing. The rule
editor shows the core's refusal in words.

Even an allowed rule such as `python script.py` still trusts whatever that script
becomes: the rule fixes the program and its first argument, and the script runs
in the same sandbox with the same authority. Outside Windows, commands are not
sandboxed at all, so a rule there is only a convenience, not a boundary.

## This chat and all chats

**This chat only** lives with the conversation's other grants: it ends when the
conversation's process ends or the workspace roots change. **All chats** is
written to the app-owned file `~/.ai-bridge/native-permission-rules.json`,
atomically, and is listed under **Settings › Behaviour & permissions › Command
rules**, where each rule can be deleted. Rules are global only; a project or
repository file is never read, so a repository cannot grant itself authority.

If that file cannot be read or is not exactly the documented shape, **no rule
applies**: the settings list says so, the turn shows one notice, and every
command asks as it did before. The file is never rewritten from a broken read.

Delegated child sessions do not inherit **this chat** rules: the existing grant
model keys grants to one conversation, and a child has its own conversation
identity and always answers with its own card. A globally stored rule is not
used for a child either: every child command keeps its own exact permission
card, which is the delegation guarantee. A prefix rule only ever covers the
conversation that created it (or, for an all-chats rule, another ordinary chat
in the same workspace and environment).

Every automatic allow is journaled in the app-owned `permission_granted` event
with the rule that allowed it, and the tool row's technical details say
**Allowed by your rule: cargo test**.

## Commands the agent may never run

**Settings › Behaviour & permissions › Command rules** also has **Denied commands**.
Type a command and its first words (`git push`, `rm -rf`) and the built-in agent is
refused that command with a clear error, before any card, in **Bypass permissions**
too and in a delegated child too. A background process counts as well.

A deny rule is global and is bound to no shell, project or environment: "never run
this" means anywhere. It lives next to the allow rules in the same file, and files
from earlier releases keep working untouched. Comparison ignores case and a
`.exe`-style suffix, and a command the app cannot read as one simple command is
searched for those words anywhere, so `git status; git push` is refused. A word put in
front does not hide them either: `timeout 600 git push`, `time`, `nice`, `command`,
`exec`, `call`, `Start-Process`, `. git push`, `source` and `&` are looked through, in
`sh`, `cmd` and PowerShell alike.

**Honestly:** this is a statement of what you want, not a security boundary. A script
that runs `git push` inside it, or a command that spells the words through a variable,
is not recognised. If the file is broken no deny rule is known: the settings list and
the turn say so, and commands ask as usual.

## Why a card appears in Bypass permissions

Bypass permissions turns most cards off, so one that still appears now says why: a
hook of yours asked for it, the change touches the `.git` folder, or the file is a hard
link to another file. Those are the only things that keep a card there.

## Giving the agent a secret without pasting it

Text pasted into a chat goes into the journal and to the model's gateway. Now the agent
can ask with `request_secret`: a card with a masked box, naming the environment
variable it wants and why. The model gets a one-use reference, never the value. The
next command it runs with that reference shows its own card naming the variable, and
reads the value from the environment. That card offers no rule. Declining it leaves the
reference usable; **Cancel** on the secret card tells the model you said no, and the
turn goes on.

The value is kept in memory for that turn only. It is hidden from command output before
that output is saved or shown, and from everything written to the journal or sent to
the model, including a file the agent reads back.

**Honestly:** this protects an honest flow. It does not stop an injected or misbehaving
agent: a command it writes can read the variable and send it anywhere, or encode it past
the hiding, which only knows the exact text. Read the command on the card before you
allow it. Child chats and plan mode cannot ask for a secret, and a background process
cannot receive one.

## Network for one command (Windows)

On Windows, commands otherwise run in an AppContainer with no network. The
card's checkbox adds the documented `internetClient` capability to that one
container and nothing else: no `privateNetworkClientServer` and no loopback
exemption. The checkbox is part of the exact approval tuple, the sandbox line
says whether network is on, and the journal keeps it. An exact command grant for
the command without network does not cover the command with network.

**Honestly:** this is network reach for that process tree, including anything it
downloads and runs. It is not a promise about what those programs do. Other
platforms have no command sandbox, so the checkbox is not shown there and the
card still says the command is not isolated.

With the command sandbox turned off in Settings
([Commands without the Windows sandbox](../124-commands_without_sandbox/en.md))
there is no container either: the command already has the network, the checkbox is
not shown, and the card says the sandbox is off.

## MCP tools

A native MCP tool's card says **Allow this tool for this chat** and binds the
exact server revision and the tool name. It ends with the chat's process lifetime
or the server revision changing, whichever comes first. There is no global MCP
allow. Sampling keeps its one-request approval and is not covered by this answer.

## What is not here

- No wildcard, regular expression or repository-declared rule.
- No allow rule creation from anywhere except a command's own approval card.
- No network in a rule, at any scope.
- No change to edit approvals, MCP calls, sampling, or the Claude Code and ACP
  adapters' own permission prompts.
